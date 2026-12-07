//! Requests to AWS: credentials from the standard AWS credential chain, the
//! region, and Signature Version 4.
//!
//! `aws-config` resolves credentials and the region exactly as the AWS CLI
//! and SDKs do: environment variables, `~/.aws/config` and `credentials`
//! profiles (including IAM Identity Center/SSO, `aws login`, role chains
//! and `credential_process`), web identity, containers and instance
//! metadata. `aws-sigv4` signs. The requests themselves go through reqwest
//! like every other provider's.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use aws_config::{BehaviorVersion, Region, SdkConfig};
use aws_credential_types::Credentials;
use aws_credential_types::provider::ProvideCredentials;
use aws_sigv4::http_request::{SignableBody, SignableRequest, SigningSettings, sign};
use aws_sigv4::sign::v4;
use aws_smithy_types::error::display::DisplayErrorContext;
use reqwest::header::HeaderValue;
use tokio::sync::{Mutex, OnceCell};

use super::ProviderError;

/// Credentials this close to expiring are refreshed before signing.
const REFRESH_MARGIN: Duration = Duration::from_secs(5 * 60);

/// One provider's view of AWS: its profile, region and signing name, with
/// the configuration and credentials resolved on first use and cached.
pub(super) struct Session {
    /// The SigV4 signing name, e.g. `bedrock`.
    service: String,
    /// A profile from the AWS config files; `None` follows `AWS_PROFILE`,
    /// then `default`.
    profile: Option<String>,
    /// Overrides the region from the environment and the profile.
    region: Option<String>,
    config: OnceCell<SdkConfig>,
    credentials: Mutex<Option<Credentials>>,
}

/// Where the credential chain will find credentials, as far as can be told
/// without resolving them (which may take a network round trip).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CredentialSource {
    /// An environment variable: access keys, a profile name, a web identity
    /// token or a container credentials endpoint.
    EnvVar(&'static str),
    /// A profile in the AWS config files.
    ConfigFiles,
}

impl Session {
    pub fn new(service: String, profile: Option<String>, region: Option<String>) -> Self {
        Self {
            service,
            profile,
            region,
            config: OnceCell::new(),
            credentials: Mutex::new(None),
        }
    }

    pub fn credential_source(&self) -> Option<CredentialSource> {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        let config_files = [
            ("AWS_CONFIG_FILE", "config"),
            ("AWS_SHARED_CREDENTIALS_FILE", "credentials"),
        ]
        .into_iter()
        .filter_map(|(env, name)| {
            std::env::var_os(env)
                .map(PathBuf::from)
                .or_else(|| Some(dirs::home_dir()?.join(".aws").join(name)))
        })
        .any(|path| path.is_file());
        credential_source(self.profile.is_some(), set, config_files)
    }

    pub async fn region(&self) -> Result<String, ProviderError> {
        self.config()
            .await
            .region()
            .map(Region::to_string)
            .ok_or_else(|| {
                ProviderError::Api(
                    "No AWS region. Set AWS_REGION, a region in your AWS profile, or \"region\" \
                     in the provider file."
                        .into(),
                )
            })
    }

    /// Sign a built request in place, with the headers and body it has now.
    pub async fn sign(&self, request: &mut reqwest::Request) -> Result<(), ProviderError> {
        let credentials = self.credentials().await?;
        let region = self.region().await?;
        sign_request(
            request,
            &credentials,
            &region,
            &self.service,
            SystemTime::now(),
        )
        .map_err(|e| ProviderError::Api(format!("Couldn't sign the request for AWS: {e}")))
    }

    async fn config(&self) -> &SdkConfig {
        self.config
            .get_or_init(|| async {
                let mut loader = aws_config::defaults(BehaviorVersion::latest());
                if let Some(profile) = &self.profile {
                    loader = loader.profile_name(profile);
                }
                if let Some(region) = &self.region {
                    loader = loader.region(Region::new(region.clone()));
                }
                loader.load().await
            })
            .await
    }

    /// Cached until close to expiry: resolving may call AWS (SSO, STS).
    async fn credentials(&self) -> Result<Credentials, ProviderError> {
        let mut cached = self.credentials.lock().await;
        let fresh = |c: &Credentials| {
            c.expiry()
                .is_none_or(|expiry| expiry > SystemTime::now() + REFRESH_MARGIN)
        };
        if let Some(credentials) = cached.as_ref().filter(|c| fresh(c)) {
            return Ok(credentials.clone());
        }
        let provider = self
            .config()
            .await
            .credentials_provider()
            .ok_or_else(|| ProviderError::Api("AWS credentials aren't configured.".into()))?;
        let credentials = provider.provide_credentials().await.map_err(|e| {
            ProviderError::Api(format!(
                "Couldn't get AWS credentials: {}",
                DisplayErrorContext(e)
            ))
        })?;
        *cached = Some(credentials.clone());
        Ok(credentials)
    }
}

/// The credential chain's order: environment keys, then a profile, then
/// web identity and container credentials. Instance metadata, last in the
/// chain, can't be detected without asking it.
fn credential_source(
    named_profile: bool,
    env_set: impl Fn(&str) -> bool,
    config_files: bool,
) -> Option<CredentialSource> {
    const BEFORE_PROFILES: &str = "AWS_ACCESS_KEY_ID";
    const AFTER_PROFILES: [&str; 3] = [
        "AWS_WEB_IDENTITY_TOKEN_FILE",
        "AWS_CONTAINER_CREDENTIALS_FULL_URI",
        "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
    ];
    if env_set(BEFORE_PROFILES) {
        return Some(CredentialSource::EnvVar(BEFORE_PROFILES));
    }
    if named_profile {
        return Some(CredentialSource::ConfigFiles);
    }
    if env_set("AWS_PROFILE") {
        return Some(CredentialSource::EnvVar("AWS_PROFILE"));
    }
    if let Some(name) = AFTER_PROFILES.into_iter().find(|name| env_set(name)) {
        return Some(CredentialSource::EnvVar(name));
    }
    config_files.then_some(CredentialSource::ConfigFiles)
}

/// Add the SigV4 headers (`authorization`, `x-amz-date` and, for temporary
/// credentials, `x-amz-security-token`) for the request as it is.
fn sign_request(
    request: &mut reqwest::Request,
    credentials: &Credentials,
    region: &str,
    service: &str,
    time: SystemTime,
) -> Result<(), String> {
    let identity = credentials.clone().into();
    let params = v4::SigningParams::builder()
        .identity(&identity)
        .region(region)
        .name(service)
        .time(time)
        .settings(SigningSettings::default())
        .build()
        .map_err(|e| e.to_string())?
        .into();
    let signed_headers = {
        let headers = request
            .headers()
            .iter()
            .filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?)));
        // Request bodies here are always in memory (JSON or none).
        let body = request
            .body()
            .and_then(|b| b.as_bytes())
            .unwrap_or_default();
        let signable = SignableRequest::new(
            request.method().as_str(),
            request.url().as_str(),
            headers,
            SignableBody::Bytes(body),
        )
        .map_err(|e| e.to_string())?;
        let (instructions, _signature) = sign(signable, &params)
            .map_err(|e| e.to_string())?
            .into_parts();
        instructions.into_parts().0
    };
    for header in signed_headers {
        let mut value = HeaderValue::from_str(header.value()).map_err(|e| e.to_string())?;
        value.set_sensitive(header.sensitive());
        request.headers_mut().insert(header.name(), value);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `get-vanilla` and `post-vanilla` from the AWS SigV4 test suite (the
    /// copy in aws-sigv4's `aws-signing-test-suite/v4`).
    #[test]
    fn signs_the_aws_test_suite_requests() {
        let credentials = Credentials::new(
            "AKIDEXAMPLE",
            "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            None,
            None,
            "test",
        );
        // 2015-08-30T12:36:00Z
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_440_938_160);
        let client = reqwest::Client::new();
        let signature = |request: reqwest::RequestBuilder| {
            let mut request = request.build().unwrap();
            sign_request(&mut request, &credentials, "us-east-1", "service", time).unwrap();
            assert_eq!(request.headers()["x-amz-date"], "20150830T123600Z");
            request.headers()["authorization"]
                .to_str()
                .unwrap()
                .to_owned()
        };
        let expected = |signature: &str| {
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature={signature}"
            )
        };
        assert_eq!(
            signature(client.get("https://example.amazonaws.com/")),
            expected("5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31")
        );
        assert_eq!(
            signature(client.post("https://example.amazonaws.com/")),
            expected("5da7c1a2acd57cee7505fc6676e4e544621c30862966e37dddb68e92efbe5d6b")
        );
    }

    #[test]
    fn temporary_credentials_add_the_session_token_and_paths_are_signed_encoded() {
        let credentials = Credentials::new("AKID", "secret", Some("token".into()), None, "test");
        let mut request = reqwest::Client::new()
            .post("https://bedrock-runtime.us-west-2.amazonaws.com/model/anthropic.claude-haiku-4-5-20251001-v1%3A0/converse-stream")
            .header("content-type", "application/json")
            .body("{}")
            .build()
            .unwrap();
        sign_request(
            &mut request,
            &credentials,
            "us-west-2",
            "bedrock",
            SystemTime::now(),
        )
        .unwrap();
        assert_eq!(request.headers()["x-amz-security-token"], "token");
        assert!(request.headers()["x-amz-security-token"].is_sensitive());
        let authorization = request.headers()["authorization"].to_str().unwrap();
        assert!(authorization.contains("/us-west-2/bedrock/aws4_request"));
        assert!(
            authorization
                .contains("SignedHeaders=content-type;host;x-amz-date;x-amz-security-token")
        );
        assert!(
            request.url().path().contains("v1%3A0"),
            "the id stays encoded in the URL"
        );
    }

    #[test]
    fn credential_sources_follow_the_chain_order() {
        let env = |names: &'static [&'static str]| move |name: &str| names.contains(&name);
        let source = credential_source;
        assert_eq!(
            source(true, env(&["AWS_ACCESS_KEY_ID", "AWS_PROFILE"]), true),
            Some(CredentialSource::EnvVar("AWS_ACCESS_KEY_ID"))
        );
        assert_eq!(
            source(true, env(&["AWS_PROFILE"]), true),
            Some(CredentialSource::ConfigFiles),
            "the provider file's profile wins over AWS_PROFILE"
        );
        assert_eq!(
            source(false, env(&["AWS_PROFILE"]), false),
            Some(CredentialSource::EnvVar("AWS_PROFILE"))
        );
        assert_eq!(
            source(false, env(&["AWS_WEB_IDENTITY_TOKEN_FILE"]), true),
            Some(CredentialSource::EnvVar("AWS_WEB_IDENTITY_TOKEN_FILE"))
        );
        assert_eq!(
            source(false, env(&[]), true),
            Some(CredentialSource::ConfigFiles)
        );
        assert_eq!(source(false, env(&[]), false), None);
    }
}
