//! Where a plain `ws://` or `http://` hop may go (docs/multiplayer/protocol.md
//! §3.2). How private its network must be depends on what crosses it in the
//! clear.

use std::net::IpAddr;

use anyhow::{Result, bail};
use reqwest::Url;

use crate::link::LinkError;

/// What a plain hop carries that the network could read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carrying {
    /// Runners' HTTP v1: a bearer token that anyone who reads it can use.
    /// Only a link the network encrypts itself may carry it: this machine
    /// (an SSH tunnel), or Tailscale, whose traffic WireGuard encrypts.
    BearerToken,
    /// A Chamber session: Noise end to end, with the host key pinned from
    /// the invite, so a hop can neither read it nor stand in for the host.
    /// What shows is that two machines talk, which the local network sees
    /// anyway; the internet's routers aren't told even that.
    Noise,
}

/// Whether a plain hop to `ip` may carry `carrying`. Tailscale's IPv4 range
/// is the shared address space of RFC 6598, so carrier NAT is in it too.
pub fn allows_plain(ip: IpAddr, carrying: Carrying) -> bool {
    let (loopback, tailscale, local_network) = match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            let tailscale = a == 100 && b & 0xc0 == 64;
            // RFC 1918 and 169.254.0.0/16.
            let local = ip.is_private() || ip.is_link_local();
            (ip.is_loopback(), tailscale, local)
        }
        IpAddr::V6(ip) => {
            let tailscale = ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0];
            // fc00::/7 and fe80::/10.
            let local = ip.is_unique_local() || ip.is_unicast_link_local();
            (ip.is_loopback(), tailscale, local)
        }
    };
    match carrying {
        Carrying::BearerToken => loopback || tailscale,
        Carrying::Noise => loopback || tailscale || local_network,
    }
}

/// Refuse a plain `url` whose host isn't, or doesn't resolve only to,
/// addresses that [`allows_plain`] lets carry `carrying`. A name is
/// resolved the system's way, so `.local` names go through mDNS.
/// `https://` and `wss://` always pass.
pub async fn require_private_or_tls(url: &Url, carrying: Carrying) -> Result<()> {
    if matches!(url.scheme(), "https" | "wss") {
        return Ok(());
    }
    let Some(host) = url.host_str() else {
        bail!("{url} has no host");
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let addresses: Vec<IpAddr> = match host.parse() {
        Ok(ip) => vec![ip],
        Err(_) if host == "localhost" => return Ok(()),
        Err(_) => {
            let port = url.port_or_known_default().unwrap_or(80);
            tokio::net::lookup_host((host, port))
                .await
                .map_err(|e| LinkError::Unreachable(format!("{host}: {e}")))?
                .map(|address| address.ip())
                .collect()
        }
    };
    if !addresses.is_empty() && addresses.iter().all(|ip| allows_plain(*ip, carrying)) {
        return Ok(());
    }
    let scheme = url.scheme();
    let secure = if scheme == "ws" { "wss://" } else { "https://" };
    match carrying {
        Carrying::BearerToken => bail!(
            "{url} is plain {scheme}:// on a network that can read it. Use {secure}, an SSH tunnel or Tailscale."
        ),
        Carrying::Noise => bail!(
            "{url} is plain {scheme}:// outside your own network. Use {secure}, Tailscale or a relay."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(ip: &str, carrying: Carrying) -> bool {
        allows_plain(ip.parse().unwrap(), carrying)
    }

    #[test]
    fn chamber_goes_plain_on_this_machine_tailscale_and_the_local_network() {
        for ip in [
            "127.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            // Tailscale, and carrier NAT in the same range.
            "100.64.0.1",
            "100.101.102.103",
            "100.127.255.254",
            "fd7a:115c:a1e0::1",
            // RFC 1918.
            "10.0.0.2",
            "172.16.5.4",
            "172.31.255.1",
            "192.168.1.20",
            "::ffff:192.168.1.20",
            // Link-local, and IPv6 unique local.
            "169.254.10.20",
            "fe80::1",
            "fd12:3456:789a::1",
        ] {
            assert!(allowed(ip, Carrying::Noise), "{ip}");
        }
    }

    #[test]
    fn chamber_never_goes_plain_across_the_internet() {
        for ip in [
            "8.8.8.8",
            "1.1.1.1",
            "172.32.0.1",
            "100.128.0.1",
            "192.0.2.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.251",
            "::ffff:8.8.8.8",
            "2001:4860:4860::8888",
            "ff02::1",
            "::",
        ] {
            assert!(!allowed(ip, Carrying::Noise), "{ip}");
        }
    }

    #[test]
    fn a_bearer_token_goes_plain_only_on_this_machine_or_tailscale() {
        for ip in ["127.0.0.1", "::1", "100.101.102.103", "fd7a:115c:a1e0::1"] {
            assert!(allowed(ip, Carrying::BearerToken), "{ip}");
        }
        for ip in [
            "192.168.1.20",
            "10.0.0.2",
            "172.16.5.4",
            "169.254.10.20",
            "fe80::1",
            "fd12:3456:789a::1",
            "::ffff:10.0.0.2",
            "8.8.8.8",
        ] {
            assert!(!allowed(ip, Carrying::BearerToken), "{ip}");
        }
    }

    async fn check(url: &str, carrying: Carrying) -> Result<()> {
        require_private_or_tls(&Url::parse(url).unwrap(), carrying).await
    }

    #[tokio::test]
    async fn urls_are_held_to_the_rule_for_what_they_carry() {
        use Carrying::{BearerToken, Noise};
        check("ws://192.168.1.20:7391/chamber", Noise)
            .await
            .unwrap();
        check("ws://[fd12::1]:7391/chamber", Noise).await.unwrap();
        check("ws://100.100.1.2:7391/chamber", Noise).await.unwrap();
        check("ws://localhost:7391/chamber", Noise).await.unwrap();
        check("wss://host.example.com/chamber", Noise)
            .await
            .unwrap();
        let public = check("ws://8.8.8.8:7391/chamber", Noise).await.unwrap_err();
        assert!(public.to_string().contains("wss://"), "{public}");

        check("http://127.0.0.1:7390", BearerToken).await.unwrap();
        check("http://100.100.1.2:7390", BearerToken).await.unwrap();
        check("https://runner.example.com", BearerToken)
            .await
            .unwrap();
        let lan = check("http://192.168.1.20:7390", BearerToken)
            .await
            .unwrap_err();
        assert!(lan.to_string().contains("https://"), "{lan}");
        check("http://8.8.8.8:7390", BearerToken).await.unwrap_err();
    }
}
