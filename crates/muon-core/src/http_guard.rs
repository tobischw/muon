//! Limits for HTTP requests that carry keys or go where someone else's data
//! points (agent cards, provider files): redirects stay on their origin, so
//! headers like `X-Api-Key` never reach another host; card-driven requests
//! reach only public addresses; bodies are capped as they arrive; and URLs
//! are logged without their query, where keys may ride.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use futures::StreamExt;
use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect;

const MAX_REDIRECTS: usize = 5;

/// Follows redirects within the first request's origin only. Another origin
/// (or scheme) ends the chain, and the caller sees the 3xx response.
pub(crate) fn same_origin_redirects() -> redirect::Policy {
    redirect::Policy::custom(|attempt| {
        let first = attempt.previous().first().map(Url::origin);
        if attempt.previous().len() > MAX_REDIRECTS || first != Some(attempt.url().origin()) {
            attempt.stop()
        } else {
            attempt.follow()
        }
    })
}

/// A client builder with the settings every keyed client shares: same-origin
/// redirects and no `Referer`.
pub(crate) fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(same_origin_redirects())
        .referer(false)
}

/// Like [`builder`], but it connects only to public addresses: names that
/// resolve to loopback, private, link-local or other special addresses fail.
/// Checking at connect time leaves no window for DNS to change in between.
/// URLs with a literal address are checked with [`check_public_url`].
pub(crate) fn public_builder() -> reqwest::ClientBuilder {
    builder().dns_resolver(PublicOnly)
}

struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|addr| is_public(addr.ip()))
                .collect();
            if found.is_empty() {
                return Err(format!("{host} has no public address").into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Fails for a URL that isn't http(s), or whose host is a literal address
/// that isn't public (names are checked when they resolve).
pub(crate) fn check_public_url(url: &str) -> Result<Url, String> {
    let parsed = Url::parse(url).map_err(|_| "it isn't a valid URL".to_owned())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("it isn't http(s)".into());
    }
    match host_of(&parsed) {
        Host::Ip(ip) if !is_public(ip) => Err("it points at a private address".into()),
        Host::Name(name) if is_localhost_name(name) => Err("it points at this computer".into()),
        Host::None => Err("it has no host".into()),
        _ => Ok(parsed),
    }
}

enum Host<'a> {
    Ip(IpAddr),
    Name(&'a str),
    None,
}

fn host_of(url: &Url) -> Host<'_> {
    let Some(host) = url.host_str() else {
        return Host::None;
    };
    // IPv6 hosts keep their brackets in `host_str`.
    match host.trim_start_matches('[').trim_end_matches(']').parse() {
        Ok(ip) => Host::Ip(ip),
        Err(_) => Host::Name(host),
    }
}

/// Whether `url` is plain http to anything but this computer: keys must not
/// travel that way.
pub(crate) fn is_plain_http_off_loopback(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| u.scheme() == "http" && !is_loopback_url(&u))
}

/// Whether `url`'s host is this computer, parsed, so `localhost.evil.com`
/// isn't.
pub(crate) fn is_loopback_url(url: &Url) -> bool {
    match host_of(url) {
        Host::Ip(ip) => ip.is_loopback(),
        Host::Name(name) => is_localhost_name(name),
        Host::None => false,
    }
}

fn is_localhost_name(domain: &str) -> bool {
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    domain == "localhost" || domain.ends_with(".localhost")
}

/// An address on the public internet: not loopback, private, link-local
/// (cloud metadata lives there), shared (CGNAT), documentation, multicast,
/// unspecified or reserved, nor an IPv6 form of one of those.
pub(crate) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        // Shared address space (RFC 6598), used by carrier NAT and Tailscale.
        || (a == 100 && b & 0xc0 == 64)
        // IETF protocol assignments and benchmarking.
        || (a == 192 && b == 0 && ip.octets()[2] == 0)
        || (a == 198 && (b == 18 || b == 19))
        // Reserved for future use.
        || a >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let first = ip.segments()[0];
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        // Unique local (fc00::/7) and link-local (fe80::/10).
        || first & 0xfe00 == 0xfc00
        || first & 0xffc0 == 0xfe80
        // Documentation (2001:db8::/32).
        || (first == 0x2001 && ip.segments()[1] == 0x0db8)
        // NAT64 (64:ff9b::/96) can reach any IPv4 address, private ones included.
        || (first == 0x0064 && ip.segments()[1] == 0xff9b))
}

/// The body of `response`, failing as soon as it passes `max` bytes rather
/// than after it's all in memory.
pub(crate) async fn read_capped(
    response: reqwest::Response,
    max: usize,
) -> Result<Vec<u8>, String> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_large(max));
    }
    let mut body = Vec::new();
    let mut chunks = response.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(&chunk.map_err(|e| crate::net::describe(&e))?);
        if body.len() > max {
            return Err(too_large(max));
        }
    }
    Ok(body)
}

pub(crate) fn too_large(max: usize) -> String {
    match max >= 1024 * 1024 {
        true => format!("it's larger than {} MB", max / (1024 * 1024)),
        false => format!("it's larger than {} KB", max / 1024),
    }
}

/// `url` for logs: without its query and fragment, where keys may be.
pub(crate) fn loggable(url: &str) -> String {
    match Url::parse(url) {
        Ok(mut parsed) => {
            parsed.set_query(None);
            parsed.set_fragment(None);
            let _ = parsed.set_password(None);
            let _ = parsed.set_username("");
            parsed.to_string()
        }
        Err(_) => url.split(['?', '#']).next().unwrap_or_default().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_are_public() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
        ] {
            assert!(!is_public(private.parse().unwrap()), "{private}");
        }
        for public in ["1.1.1.1", "93.184.216.34", "2606:4700:4700::1111"] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
    }

    #[test]
    fn literal_private_hosts_are_refused_before_connecting() {
        assert!(check_public_url("https://example.com/icon.png").is_ok());
        for refused in [
            "http://127.0.0.1:8080/x",
            "http://[::1]/x",
            "http://169.254.169.254/latest/meta-data",
            "http://localhost:3000/x",
            "http://api.localhost/x",
            "file:///etc/passwd",
        ] {
            assert!(check_public_url(refused).is_err(), "{refused}");
        }
    }

    #[tokio::test]
    async fn names_that_resolve_to_private_addresses_fail() {
        let resolved = PublicOnly.resolve("localhost".parse().unwrap()).await;
        assert!(resolved.is_err());
    }

    #[test]
    fn loopback_is_parsed_not_prefixed() {
        let loopback = |u: &str| is_loopback_url(&Url::parse(u).unwrap());
        assert!(loopback("http://localhost:8080/keys"));
        assert!(loopback("http://127.0.0.1/keys"));
        assert!(loopback("http://[::1]/keys"));
        assert!(!loopback("http://localhost.evil.com/keys"));
        assert!(!loopback("http://127.0.0.1.evil.com/keys"));
        assert!(!loopback("http://evil.com/localhost"));
        assert!(is_plain_http_off_loopback("http://10.0.0.5:11434/v1"));
        assert!(!is_plain_http_off_loopback("http://localhost:11434/v1"));
        assert!(!is_plain_http_off_loopback("https://api.example.com"));
    }

    #[test]
    fn logged_urls_drop_queries_and_credentials() {
        assert_eq!(
            loggable("https://user:pw@agent.example/a2a?api_key=sk-123#x"),
            "https://agent.example/a2a"
        );
        assert_eq!(loggable("not a url?key=1"), "not a url");
    }

    /// A server that redirects every request to `to` and records each
    /// request's head, so a test can see which headers arrived where.
    async fn recorder(
        redirect_to: Option<String>,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).to_lowercase());
                let response = match &redirect_to {
                    Some(to) => format!(
                        "HTTP/1.1 307 Temporary Redirect\r\nlocation: {to}/next\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                    ),
                    None => "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok"
                        .to_owned(),
                };
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        (url, seen)
    }

    #[tokio::test]
    async fn a_redirect_to_another_origin_isnt_followed_and_keys_stay_put() {
        let (other, other_seen) = recorder(None).await;
        let (first, first_seen) = recorder(Some(other)).await;
        let client = builder().build().unwrap();
        let response = client
            .post(&first)
            .header("x-api-key", "sk-secret")
            .header("authorization", "Bearer sk-secret")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 307);
        assert_eq!(first_seen.lock().unwrap().len(), 1);
        assert!(first_seen.lock().unwrap()[0].contains("x-api-key: sk-secret"));
        assert!(
            other_seen.lock().unwrap().is_empty(),
            "the other port got a request"
        );
    }

    #[tokio::test]
    async fn bodies_are_capped_while_they_arrive() {
        let (url, _) = recorder(None).await;
        let response = reqwest::get(&url).await.unwrap();
        assert!(read_capped(response, 1).await.is_err());
        let response = reqwest::get(&url).await.unwrap();
        assert_eq!(read_capped(response, 2).await.unwrap(), b"ok");
    }
}
