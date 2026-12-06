//! The client's side of company sign-in (sso.md §3): the authorization code
//! flow with PKCE in the system browser, returning to a listener on
//! `127.0.0.1` (RFC 8252 §7.3) that takes one answer and checks its
//! `state`. The code and the PKCE verifier then go to the host, which
//! redeems them; this side never sees a token.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use aws_lc_rs::constant_time::verify_slices_are_equal;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::provider::Provider;

/// How long the person has to finish signing in.
pub const SIGN_IN_TIME: Duration = Duration::from_secs(5 * 60);
/// The redirect's path.
const CALLBACK: &str = "/callback";
/// Scopes every sign-in asks for.
const BASE_SCOPES: [&str; 3] = ["openid", "email", "profile"];
/// Parameters the flow sets itself, which a team profile can't.
pub const RESERVED_PARAMS: [&str; 8] = [
    "client_id",
    "redirect_uri",
    "response_type",
    "scope",
    "state",
    "nonce",
    "code_challenge",
    "code_challenge_method",
];
/// The longest request head the listener reads.
const MAX_HEAD: usize = 16 * 1024;

/// What the team profile says about the provider.
#[derive(Debug, Clone, Copy)]
pub struct Authorize<'a> {
    pub client_id: &'a str,
    pub scopes: &'a [String],
    pub params: &'a BTreeMap<String, String>,
    /// A fixed port for the redirect, else any free one.
    pub redirect_port: Option<u16>,
}

/// A PKCE pair (RFC 7636): the verifier stays with the sign-in, the
/// challenge goes in the browser's URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    pub fn new() -> Result<Self> {
        let verifier = random(32)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Ok(Self {
            verifier,
            challenge,
        })
    }
}

/// What to give the host once the browser came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authorized {
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
}

/// A sign-in waiting for the browser.
pub struct SignIn {
    url: String,
    state: String,
    pkce: Pkce,
    redirect_uri: String,
    listener: TcpListener,
}

/// Start signing in at `provider`, for the session whose nonce is `nonce`:
/// the listener is up, and [`SignIn::url`] is what to open in the browser.
pub async fn start(provider: &Provider, authorize: &Authorize<'_>, nonce: &str) -> Result<SignIn> {
    if let Some(reserved) = authorize
        .params
        .keys()
        .find(|k| RESERVED_PARAMS.contains(&k.as_str()))
    {
        bail!("The team's sign-in can't set {reserved}");
    }
    let discovery = provider.discovery().await?;
    let port = authorize.redirect_port.unwrap_or(0);
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .with_context(|| format!("Couldn't listen for the browser on port {port}"))?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK}");
    let state = random(32)?;
    let pkce = Pkce::new()?;
    let mut scopes: Vec<&str> = BASE_SCOPES.to_vec();
    if discovery.offers_offline_access() {
        scopes.push("offline_access");
    }
    for scope in authorize.scopes {
        if !scopes.contains(&scope.as_str()) {
            scopes.push(scope);
        }
    }
    let scope = scopes.join(" ");
    let mut url = Url::parse(&discovery.authorization_endpoint)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", authorize.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", &scope)
        .append_pair("state", &state)
        .append_pair("nonce", nonce)
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256");
    for (key, value) in authorize.params {
        url.query_pairs_mut().append_pair(key, value);
    }
    Ok(SignIn {
        url: url.into(),
        state,
        pkce,
        redirect_uri,
        listener,
    })
}

impl SignIn {
    /// The provider's sign-in page, for the system browser.
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Wait for the browser to come back, at most `within`. Requests for
    /// other paths (a browser asking for a favicon) are turned away and
    /// waited past.
    pub async fn finish(self, within: Duration) -> Result<Authorized> {
        let waiting = async {
            loop {
                let (stream, _) = self.listener.accept().await?;
                if let Some(answer) = self.serve(stream).await? {
                    return answer;
                }
            }
        };
        let code = tokio::time::timeout(within, waiting)
            .await
            .map_err(|_| anyhow::anyhow!("Signing in took too long. Try again."))??;
        Ok(Authorized {
            code,
            verifier: self.pkce.verifier,
            redirect_uri: self.redirect_uri,
        })
    }

    /// Answer one connection: `Some` with the code (or why not) for the
    /// callback, `None` for anything else.
    async fn serve(&self, mut stream: TcpStream) -> Result<Option<Result<String>>> {
        let Some(target) = read_target(&mut stream).await else {
            return Ok(None);
        };
        let Some(answer) = callback(&target, &self.state) else {
            let _ = stream.write_all(NOT_FOUND.as_bytes()).await;
            return Ok(None);
        };
        let page = match &answer {
            Ok(_) => page("Signed in. You can close this tab."),
            Err(why) => page(&format!("{why} You can close this tab.")),
        };
        let _ = stream.write_all(page.as_bytes()).await;
        let _ = stream.shutdown().await;
        Ok(Some(answer.map_err(anyhow::Error::msg)))
    }
}

/// What the browser brought back to `target` (a request's path and
/// query): `None` when it isn't the callback, else the code, or why
/// there's none. The state must be this sign-in's, or it's someone
/// else's answer.
pub fn callback(target: &str, state: &str) -> Option<Result<String, String>> {
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != CALLBACK {
        return None;
    }
    let pairs: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    let theirs = pairs.get("state").map(String::as_str).unwrap_or_default();
    if verify_slices_are_equal(theirs.as_bytes(), state.as_bytes()).is_err() {
        return Some(Err("This sign-in wasn't started here.".into()));
    }
    if let Some(error) = pairs.get("error") {
        let why = match error.as_str() {
            "access_denied" => "Signing in was cancelled.".to_owned(),
            other => format!("The provider said {other}."),
        };
        return Some(Err(why));
    }
    match pairs.get("code").filter(|c| !c.is_empty()) {
        Some(code) => Some(Ok(code.clone())),
        None => Some(Err("The provider sent no code.".into())),
    }
}

/// The request line's target, from a connection's first bytes.
async fn read_target(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    let read = async {
        while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < MAX_HEAD {
            let n = stream.read(&mut buf).await.ok()?;
            if n == 0 {
                break;
            }
            head.extend_from_slice(&buf[..n]);
        }
        Some(())
    };
    tokio::time::timeout(Duration::from_secs(10), read)
        .await
        .ok()??;
    let line = String::from_utf8_lossy(&head);
    let mut parts = line.lines().next()?.split_whitespace();
    (parts.next()? == "GET").then(|| parts.next().map(str::to_owned))?
}

const NOT_FOUND: &str = "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";

/// A plain page with one line, which says what happened.
fn page(line: &str) -> String {
    let escaped = line
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Muon</title>\
         <body style=\"font:18px Inter,system-ui,sans-serif;margin:20vh auto;max-width:28em;color:#121212\">\
         <p>{escaped}</p>"
    );
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\n\
         cache-control: no-store\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// `bytes` random bytes, base64url.
fn random(bytes: usize) -> Result<String> {
    let mut out = vec![0u8; bytes];
    aws_lc_rs::rand::fill(&mut out).map_err(|_| anyhow::anyhow!("no randomness"))?;
    Ok(URL_SAFE_NO_PAD.encode(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::sso::fake_issuer::{FakeIssuer, Person};

    #[test]
    fn pkce_follows_rfc_7636() {
        let pkce = Pkce::new().unwrap();
        assert_eq!(pkce.verifier.len(), 43);
        assert_eq!(
            pkce.challenge,
            URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.verifier.as_bytes()))
        );
        assert_ne!(Pkce::new().unwrap(), pkce);
        // RFC 7636 appendix B.
        let known = URL_SAFE_NO_PAD.encode(Sha256::digest(
            b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
        ));
        assert_eq!(known, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn only_this_sign_ins_state_is_taken() {
        let ok = callback("/callback?code=c0de&state=s1", "s1");
        assert_eq!(ok, Some(Ok("c0de".into())));
        let forged = callback("/callback?code=c0de&state=s2", "s1").unwrap();
        assert!(forged.unwrap_err().contains("wasn't started here"));
        let missing = callback("/callback?code=c0de", "s1").unwrap();
        assert!(missing.is_err());
        let denied = callback("/callback?error=access_denied&state=s1", "s1").unwrap();
        assert_eq!(denied.unwrap_err(), "Signing in was cancelled.");
        assert!(callback("/callback?state=s1", "s1").unwrap().is_err());
        assert_eq!(callback("/favicon.ico", "s1"), None);
    }

    #[test]
    fn pages_say_one_escaped_line() {
        let page = page("The provider said <b>no</b>.");
        assert!(page.contains("&lt;b&gt;no&lt;/b&gt;"));
        assert!(page.starts_with("HTTP/1.1 200 OK"));
    }

    #[tokio::test]
    async fn the_browser_comes_back_with_a_code_the_host_can_redeem() {
        let issuer = FakeIssuer::start("muon").await;
        issuer.add(Person::new("00u1ana", "Ana", "ana@acme.com"));
        issuer.signs_in("00u1ana");
        let provider = Provider::new(&issuer.issuer);
        let params = BTreeMap::from([("hd".to_owned(), "acme.com".to_owned())]);
        let scopes = vec!["groups".to_owned()];
        let authorize = Authorize {
            client_id: "muon",
            scopes: &scopes,
            params: &params,
            redirect_port: None,
        };
        let sign_in = start(&provider, &authorize, "n0nce").await.unwrap();
        let url = Url::parse(sign_in.url()).unwrap();
        let query: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(query["scope"], "openid email profile offline_access groups");
        assert_eq!(
            (query["nonce"].as_str(), query["hd"].as_str()),
            ("n0nce", "acme.com")
        );
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(query["redirect_uri"].starts_with("http://127.0.0.1:"));

        // The "browser": the provider redirects back to the listener.
        let browser = tokio::spawn({
            let url = sign_in.url().to_owned();
            let issuer = issuer.clone();
            async move { issuer.browse(&url).await }
        });
        let authorized = sign_in.finish(Duration::from_secs(10)).await.unwrap();
        assert!(browser.await.unwrap().contains("Signed in."));
        let client = super::super::tokens::Client {
            id: "muon",
            secret: None,
        };
        let tokens = super::super::tokens::redeem(
            &provider,
            client,
            &authorized.code,
            &authorized.verifier,
            &authorized.redirect_uri,
        )
        .await
        .unwrap();
        assert!(tokens.id_token.is_some());
    }

    #[tokio::test]
    async fn a_profile_cant_set_what_the_flow_sets() {
        let issuer = FakeIssuer::start("muon").await;
        let provider = Provider::new(&issuer.issuer);
        let params =
            BTreeMap::from([("redirect_uri".to_owned(), "https://evil.example".to_owned())]);
        let authorize = Authorize {
            client_id: "muon",
            scopes: &[],
            params: &params,
            redirect_port: None,
        };
        assert!(start(&provider, &authorize, "n").await.is_err());
    }
}
