//! A fake OpenID Connect provider for tests: a local HTTP server with a
//! discovery document, signing keys it can rotate, an authorization
//! endpoint that signs in whoever the test says, and a token endpoint for
//! codes and refreshes, which stops vouching for people on request.
//! Nothing here touches a real provider.

use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _, RSA_PKCS1_SHA256, RsaKeyPair,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use reqwest::Url;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;

use super::browser::Pkce;
use crate::protocol::now_ms;

/// Someone the provider knows.
#[derive(Debug, Clone)]
pub struct Person {
    sub: String,
    name: String,
    email: String,
    groups: Vec<String>,
    hd: Option<String>,
    picture: Option<String>,
}

impl Person {
    pub fn new(sub: &str, name: &str, email: &str) -> Self {
        Self {
            sub: sub.into(),
            name: name.into(),
            email: email.into(),
            groups: Vec::new(),
            hd: None,
            picture: None,
        }
    }

    /// Their account's picture is at `url` (the `picture` claim).
    pub fn with_picture(mut self, url: &str) -> Self {
        self.picture = Some(url.into());
        self
    }

    pub fn in_groups(mut self, groups: &[&str]) -> Self {
        self.groups = groups.iter().map(|g| (*g).to_owned()).collect();
        self
    }
}

enum SigningKey {
    Rsa(RsaKeyPair),
    Ec(EcdsaKeyPair),
}

struct Key {
    kid: String,
    key: SigningKey,
}

impl Key {
    fn rsa(kid: String) -> Self {
        let pair = RsaKeyPair::generate(KeySize::Rsa2048).expect("an RSA key");
        Self {
            kid,
            key: SigningKey::Rsa(pair),
        }
    }

    fn ec(kid: String) -> Self {
        let pair = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).expect("an EC key");
        Self {
            kid,
            key: SigningKey::Ec(pair),
        }
    }

    fn alg(&self) -> &'static str {
        match self.key {
            SigningKey::Rsa(_) => "RS256",
            SigningKey::Ec(_) => "ES256",
        }
    }

    fn sign(&self, message: &[u8]) -> Vec<u8> {
        match &self.key {
            SigningKey::Rsa(pair) => {
                let mut signature = vec![0; pair.public_modulus_len()];
                pair.sign(
                    &RSA_PKCS1_SHA256,
                    &SystemRandom::new(),
                    message,
                    &mut signature,
                )
                .expect("an RSA signature");
                signature
            }
            SigningKey::Ec(pair) => pair
                .sign(&SystemRandom::new(), message)
                .expect("an EC signature")
                .as_ref()
                .to_vec(),
        }
    }

    fn jwk(&self) -> Value {
        let b64 = |bytes: &[u8]| URL_SAFE_NO_PAD.encode(bytes);
        match &self.key {
            SigningKey::Rsa(pair) => {
                let public = pair.public_key();
                json!({ "kty": "RSA", "use": "sig", "alg": "RS256", "kid": self.kid,
                        "n": b64(public.modulus().big_endian_without_leading_zero()),
                        "e": b64(public.exponent().big_endian_without_leading_zero()) })
            }
            SigningKey::Ec(pair) => {
                let point = pair.public_key().as_ref();
                json!({ "kty": "EC", "use": "sig", "alg": "ES256", "kid": self.kid, "crv": "P-256",
                        "x": b64(&point[1..33]), "y": b64(&point[33..65]) })
            }
        }
    }
}

/// A code the authorization endpoint gave out.
struct Grant {
    sub: String,
    nonce: Option<String>,
    challenge: String,
    redirect_uri: String,
}

struct State {
    issuer: String,
    client_id: String,
    secret: Option<String>,
    keys: Vec<Key>,
    people: BTreeMap<String, Person>,
    signing_in: Option<String>,
    codes: BTreeMap<String, Grant>,
    refresh_tokens: BTreeMap<String, String>,
    stopped: BTreeSet<String>,
    jwks_fetches: usize,
    next_kid: u32,
    /// Files at `/pictures/<name>`: their content type and bytes.
    pictures: BTreeMap<String, (String, Vec<u8>)>,
}

/// The fake provider. Clones share it; it serves until the test ends.
#[derive(Clone)]
pub struct FakeIssuer {
    pub issuer: String,
    state: Arc<Mutex<State>>,
}

impl FakeIssuer {
    /// A provider on a free local port, for the app registration `client_id`.
    pub async fn start(client_id: &str) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let issuer = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let state = Arc::new(Mutex::new(State {
            issuer: issuer.clone(),
            client_id: client_id.into(),
            secret: None,
            keys: vec![Key::rsa("k1".into())],
            people: BTreeMap::new(),
            signing_in: None,
            codes: BTreeMap::new(),
            refresh_tokens: BTreeMap::new(),
            stopped: BTreeSet::new(),
            jwks_fetches: 0,
            next_kid: 2,
            pictures: BTreeMap::new(),
        }));
        let fake = Self { issuer, state };
        let serving = fake.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let fake = serving.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let fake = fake.clone();
                        async move { Ok::<_, Infallible>(fake.respond(request).await) }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        fake
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn add(&self, person: Person) {
        self.state().people.insert(person.sub.clone(), person);
    }

    /// Give `sub` Google's `hd` claim.
    pub fn hosted_domain(&self, sub: &str, hd: &str) {
        self.state().people.get_mut(sub).unwrap().hd = Some(hd.into());
    }

    pub fn set_groups(&self, sub: &str, groups: &[&str]) {
        self.state().people.get_mut(sub).unwrap().groups =
            groups.iter().map(|g| (*g).to_owned()).collect();
    }

    /// Serve `bytes` as `content_type` at `/pictures/<name>`; answers its URL.
    pub fn serve_picture(&self, name: &str, content_type: &str, bytes: Vec<u8>) -> String {
        let mut state = self.state();
        state
            .pictures
            .insert(name.into(), (content_type.into(), bytes));
        format!("{}/pictures/{name}", state.issuer)
    }

    /// The next browser sign-in is `sub`'s.
    pub fn signs_in(&self, sub: &str) {
        self.state().signing_in = Some(sub.into());
    }

    /// Refuse refreshes for `sub` from now on, as when someone is removed.
    pub fn stop_vouching(&self, sub: &str) {
        self.state().stopped.insert(sub.into());
    }

    /// The client must authenticate with `secret`.
    pub fn require_secret(&self, secret: &str) {
        self.state().secret = Some(secret.into());
    }

    pub fn current_kid(&self) -> String {
        self.state().keys.last().unwrap().kid.clone()
    }

    pub fn jwks_fetches(&self) -> usize {
        self.state().jwks_fetches
    }

    /// Sign with a new RSA key from now on, publishing the old ones too if
    /// `keep_old`. Answers the new key id.
    pub fn rotate(&self, keep_old: bool) -> String {
        let mut state = self.state();
        let kid = format!("k{}", state.next_kid);
        state.next_kid += 1;
        if !keep_old {
            state.keys.clear();
        }
        state.keys.push(Key::rsa(kid.clone()));
        kid
    }

    /// Sign with a new P-256 key from now on, keeping the others.
    pub fn rotate_to_ec(&self) -> String {
        let mut state = self.state();
        let kid = format!("k{}", state.next_kid);
        state.next_kid += 1;
        state.keys.push(Key::ec(kid.clone()));
        kid
    }

    /// Publish only the key it signs with now.
    pub fn retire_old_keys(&self) {
        let mut state = self.state();
        let current = state.keys.pop().unwrap();
        state.keys = vec![current];
    }

    /// An ID token for `sub`, signed with the current key, with `changes`
    /// made to its claims (`null` removes one).
    pub fn id_token(&self, sub: &str, nonce: Option<&str>, changes: Value) -> String {
        let state = self.state();
        let claims = claims(&state, sub, nonce, &changes);
        sign(state.keys.last().unwrap(), &claims)
    }

    pub fn unsigned(&self, sub: &str) -> String {
        let claims = claims(&self.state(), sub, Some("n0nce"), &json!({}));
        let head = URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#);
        format!("{head}.{}.", URL_SAFE_NO_PAD.encode(claims.to_string()))
    }

    /// HS256, keyed with the provider's public key, as in the classic attack.
    pub fn hmac_signed(&self, sub: &str) -> String {
        let state = self.state();
        let claims = claims(&state, sub, Some("n0nce"), &json!({}));
        let head = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT","kid":"k1"}"#);
        let message = format!("{head}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
        let secret = state.keys[0].jwk().to_string();
        let key = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, secret.as_bytes());
        let tag = aws_lc_rs::hmac::sign(&key, message.as_bytes());
        format!("{message}.{}", URL_SAFE_NO_PAD.encode(tag.as_ref()))
    }

    /// Signed with a key the provider never published.
    pub fn signed_by_stranger(&self, sub: &str) -> String {
        let claims = claims(&self.state(), sub, Some("n0nce"), &json!({}));
        sign(&Key::rsa("stranger".into()), &claims)
    }

    /// A code for `sub`, as if they signed in through the browser: its
    /// PKCE verifier and redirect URI.
    pub fn code_for(&self, sub: &str, nonce: &str) -> (String, String, String) {
        let pkce = Pkce::new().unwrap();
        let code = random();
        let redirect_uri = "http://127.0.0.1:9/callback".to_owned();
        self.state().codes.insert(
            code.clone(),
            Grant {
                sub: sub.into(),
                nonce: Some(nonce.into()),
                challenge: pkce.challenge,
                redirect_uri: redirect_uri.clone(),
            },
        );
        (code, pkce.verifier, redirect_uri)
    }

    /// Be the browser: open `url` at the provider, follow its redirect back
    /// to the loopback listener, and answer the page it showed.
    pub async fn browse(&self, url: &str) -> String {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let answer = http.get(url).send().await.unwrap();
        assert_eq!(
            answer.status(),
            StatusCode::FOUND,
            "the provider didn't redirect"
        );
        let back = answer.headers()["location"].to_str().unwrap().to_owned();
        http.get(back).send().await.unwrap().text().await.unwrap()
    }

    async fn respond(&self, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let path = request.uri().path().to_owned();
        let query = request.uri().query().unwrap_or_default().to_owned();
        let basic = request
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = request.into_body().collect().await.unwrap().to_bytes();
        match path.as_str() {
            "/.well-known/openid-configuration" => self.discovery(),
            "/jwks" => {
                let mut state = self.state();
                state.jwks_fetches += 1;
                let keys: Vec<Value> = state.keys.iter().map(Key::jwk).collect();
                answer(StatusCode::OK, json!({ "keys": keys }))
            }
            "/authorize" => self.authorize(&pairs(&query)),
            "/token" => self.token(&pairs(&String::from_utf8_lossy(&body)), basic),
            picture if picture.starts_with("/pictures/") => {
                let name = &picture["/pictures/".len()..];
                match self.state().pictures.get(name).cloned() {
                    Some((content_type, bytes)) => Response::builder()
                        .header("content-type", content_type)
                        .body(Full::new(Bytes::from(bytes)))
                        .unwrap(),
                    None => answer(StatusCode::NOT_FOUND, json!({})),
                }
            }
            _ => answer(StatusCode::NOT_FOUND, json!({})),
        }
    }

    fn discovery(&self) -> Response<Full<Bytes>> {
        let at = |path: &str| format!("{}{path}", self.issuer);
        answer(
            StatusCode::OK,
            json!({
                "issuer": self.issuer,
                "authorization_endpoint": at("/authorize"),
                "token_endpoint": at("/token"),
                "jwks_uri": at("/jwks"),
                "scopes_supported": ["openid", "email", "profile", "offline_access", "groups"],
                "response_types_supported": ["code"],
                "grant_types_supported": ["authorization_code", "refresh_token"],
                "code_challenge_methods_supported": ["S256"],
                "id_token_signing_alg_values_supported": ["RS256", "ES256"],
                "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post", "none"],
            }),
        )
    }

    fn authorize(&self, query: &BTreeMap<String, String>) -> Response<Full<Bytes>> {
        let mut state = self.state();
        let wanted = |k: &str| query.get(k).cloned().unwrap_or_default();
        if wanted("client_id") != state.client_id || wanted("code_challenge_method") != "S256" {
            return answer(
                StatusCode::BAD_REQUEST,
                json!({ "error": "invalid_request" }),
            );
        }
        let sub = state
            .signing_in
            .clone()
            .expect("the test says who signs in");
        let code = random();
        state.codes.insert(
            code.clone(),
            Grant {
                sub,
                nonce: query.get("nonce").cloned(),
                challenge: wanted("code_challenge"),
                redirect_uri: wanted("redirect_uri"),
            },
        );
        let mut back = Url::parse(&wanted("redirect_uri")).unwrap();
        back.query_pairs_mut()
            .append_pair("code", &code)
            .append_pair("state", &wanted("state"));
        Response::builder()
            .status(StatusCode::FOUND)
            .header("location", back.as_str())
            .body(Full::new(Bytes::new()))
            .unwrap()
    }

    fn token(
        &self,
        form: &BTreeMap<String, String>,
        basic: Option<String>,
    ) -> Response<Full<Bytes>> {
        let mut state = self.state();
        let (client, secret) = match basic.as_deref().and_then(|b| b.strip_prefix("Basic ")) {
            Some(encoded) => {
                let decoded = String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap();
                let (id, secret) = decoded.split_once(':').unwrap();
                (id.to_owned(), Some(secret.to_owned()))
            }
            None => (
                form.get("client_id").cloned().unwrap_or_default(),
                form.get("client_secret").cloned(),
            ),
        };
        if client != state.client_id || (state.secret.is_some() && secret != state.secret) {
            return answer(
                StatusCode::UNAUTHORIZED,
                json!({ "error": "invalid_client" }),
            );
        }
        let refused = || answer(StatusCode::BAD_REQUEST, json!({ "error": "invalid_grant" }));
        let field = |k: &str| form.get(k).cloned().unwrap_or_default();
        let (sub, nonce) = match field("grant_type").as_str() {
            "authorization_code" => {
                let Some(grant) = state.codes.remove(&field("code")) else {
                    return refused();
                };
                let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(field("code_verifier")));
                if challenge != grant.challenge || field("redirect_uri") != grant.redirect_uri {
                    return refused();
                }
                (grant.sub, grant.nonce)
            }
            "refresh_token" => match state.refresh_tokens.remove(&field("refresh_token")) {
                Some(sub) if !state.stopped.contains(&sub) => (sub, None),
                _ => return refused(),
            },
            _ => {
                return answer(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "unsupported_grant_type" }),
                );
            }
        };
        if state.stopped.contains(&sub) {
            return refused();
        }
        let refresh_token = random();
        state
            .refresh_tokens
            .insert(refresh_token.clone(), sub.clone());
        let claims = claims(&state, &sub, nonce.as_deref(), &json!({}));
        let id_token = sign(state.keys.last().unwrap(), &claims);
        answer(
            StatusCode::OK,
            json!({ "id_token": id_token, "refresh_token": refresh_token,
                    "access_token": random(), "token_type": "Bearer", "expires_in": 3600 }),
        )
    }
}

fn claims(state: &State, sub: &str, nonce: Option<&str>, changes: &Value) -> Value {
    let person = state
        .people
        .get(sub)
        .cloned()
        .unwrap_or_else(|| Person::new(sub, sub, ""));
    let now = now_ms() / 1000;
    let mut claims: Map<String, Value> = json!({
        "iss": state.issuer,
        "sub": sub,
        "aud": state.client_id,
        "iat": now,
        "exp": now + 3600,
        "name": person.name,
        "email": person.email,
        "email_verified": true,
        "groups": person.groups,
    })
    .as_object()
    .unwrap()
    .clone();
    if let Some(nonce) = nonce {
        claims.insert("nonce".into(), json!(nonce));
    }
    if let Some(hd) = person.hd {
        claims.insert("hd".into(), json!(hd));
    }
    if let Some(picture) = person.picture {
        claims.insert("picture".into(), json!(picture));
    }
    for (key, value) in changes.as_object().unwrap() {
        match value {
            Value::Null => claims.remove(key),
            value => claims.insert(key.clone(), value.clone()),
        };
    }
    Value::Object(claims)
}

fn sign(key: &Key, claims: &Value) -> String {
    let head = json!({ "alg": key.alg(), "typ": "JWT", "kid": key.kid });
    let message = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(head.to_string()),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let signature = key.sign(message.as_bytes());
    format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature))
}

fn pairs(query: &str) -> BTreeMap<String, String> {
    Url::parse(&format!("http://x/?{query}"))
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

fn answer(status: StatusCode, body: Value) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

fn random() -> String {
    let mut bytes = [0u8; 16];
    aws_lc_rs::rand::fill(&mut bytes).unwrap();
    URL_SAFE_NO_PAD.encode(bytes)
}
