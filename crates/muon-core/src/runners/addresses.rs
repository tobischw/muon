//! Where people on other computers reach a sharing desktop: this Mac's own
//! addresses on Tailscale and, with `multiplayer.lan`, on the local network,
//! and the order invites carry them in, with the relays' (protocol §3.2,
//! §3.7).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use crate::chamber::HostId;
use crate::chamber::relay;

/// This Mac's addresses that others may reach it at, in the order the
/// system lists its interfaces: on Tailscale, and with `lan`, on the local
/// network.
pub(super) fn this_macs_addresses(lan: bool) -> Vec<IpAddr> {
    let mut found = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills `list` with a linked list we free below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return found;
    }
    let mut entry = list;
    while !entry.is_null() {
        // SAFETY: `entry` is a node of the list getifaddrs returned.
        let ifaddr = unsafe { &*entry };
        if !ifaddr.ifa_addr.is_null()
            // SAFETY: checked non-null; every sockaddr starts with its family.
            && i32::from(unsafe { (*ifaddr.ifa_addr).sa_family }) == libc::AF_INET
        {
            // SAFETY: an AF_INET address is a sockaddr_in.
            let addr = unsafe { &*(ifaddr.ifa_addr as *const libc::sockaddr_in) };
            let ip = Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr));
            if reachable_at(ip, ifaddr.ifa_flags, lan) && !found.contains(&IpAddr::V4(ip)) {
                found.push(IpAddr::V4(ip));
            }
        }
        entry = ifaddr.ifa_next;
    }
    // SAFETY: `list` came from getifaddrs and is freed once.
    unsafe { libc::freeifaddrs(list) };
    found
}

/// Whether others may reach this Mac at `ip`, an address of an interface
/// with `flags`. Local network addresses are private IPv4 (RFC 1918) on an
/// interface that's up and isn't a tunnel: a VPN's network isn't the room
/// you're in. IPv6 is left out: its private addresses rotate, and its
/// link-local ones need an interface name that differs on every Mac.
fn reachable_at(ip: Ipv4Addr, flags: u32, lan: bool) -> bool {
    let has = |flag: i32| flags & flag as u32 != 0;
    if !has(libc::IFF_UP) {
        return false;
    }
    if is_tailscale(IpAddr::V4(ip)) {
        return true;
    }
    lan && ip.is_private()
        && has(libc::IFF_RUNNING)
        && !has(libc::IFF_LOOPBACK)
        && !has(libc::IFF_POINTOPOINT)
}

/// An address in Tailscale's IPv4 range (100.64.0.0/10).
pub(super) fn is_tailscale(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64)
}

/// What invites carry, in the order clients try them: Tailscale, the
/// relays, the local network, then `listen` itself (this Mac, or an SSH
/// tunnel to it). `network` are this Mac's addresses that answer on
/// `listen`'s port.
///
/// A client keeps the first address that works, so the ones that work
/// wherever it goes come first. Local network addresses come after the
/// relays: they change with the network and answer only on it, and the
/// same private address is someone else's computer on another network.
pub(super) fn invite_addresses(
    listen: SocketAddr,
    network: &[IpAddr],
    relays: &[String],
    host: &HostId,
) -> Vec<String> {
    let url = |ip: &IpAddr| format!("ws://{}/chamber", SocketAddr::new(*ip, listen.port()));
    // A listener on every interface is reached here as this Mac.
    let this_mac = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    let (tailnet, local): (Vec<&IpAddr>, Vec<&IpAddr>) =
        network.iter().partition(|ip| is_tailscale(**ip));
    let mut addresses: Vec<String> = Vec::new();
    let all = tailnet
        .into_iter()
        .map(url)
        .chain(relays.iter().map(|r| relay::client_address(r, host)))
        .chain(local.into_iter().map(url))
        .chain(std::iter::once(url(&this_mac)));
    for address in all {
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    addresses
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::plain::{Carrying, allows_plain};

    const WIFI: i32 = libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_BROADCAST;
    const TUNNEL: i32 = libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_POINTOPOINT;
    const LOOPBACK: i32 = libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_LOOPBACK;

    fn reachable(ip: &str, flags: i32, lan: bool) -> bool {
        reachable_at(ip.parse().unwrap(), flags as u32, lan)
    }

    #[test]
    fn the_local_network_is_private_ipv4_on_wifi_or_ethernet() {
        for ip in ["192.168.1.20", "10.0.0.2", "172.16.5.4"] {
            assert!(reachable(ip, WIFI, true), "{ip}");
            assert!(!reachable(ip, WIFI, false), "{ip} with Same network off");
        }
        // A VPN's tunnel, this Mac only, a self-assigned address, a public
        // one, and an interface that's down.
        assert!(!reachable("10.8.0.2", TUNNEL, true));
        assert!(!reachable("127.0.0.1", LOOPBACK, true));
        assert!(!reachable("169.254.10.20", WIFI, true));
        assert!(!reachable("203.0.113.7", WIFI, true));
        assert!(!reachable("192.168.1.20", libc::IFF_BROADCAST, true));
    }

    #[test]
    fn tailscale_counts_whatever_the_setting() {
        assert!(reachable("100.101.1.2", TUNNEL, false));
        assert!(reachable("100.101.1.2", TUNNEL, true));
        assert!(!reachable("100.101.1.2", 0, true));
    }

    #[test]
    fn invites_offer_tailscale_then_relays_then_the_local_network_then_this_mac() {
        let network: Vec<IpAddr> = vec![
            "192.168.1.20".parse().unwrap(),
            "100.101.1.2".parse().unwrap(),
        ];
        let relays = vec!["wss://relay.example.org".to_owned()];
        let host: HostId = "h_7q2mx4kdhw3ra5ntj6bzyfe2lu".into();
        let listen = "127.0.0.1:7391".parse().unwrap();
        let addresses = invite_addresses(listen, &network, &relays, &host);
        assert_eq!(
            addresses,
            [
                "ws://100.101.1.2:7391/chamber",
                "wss://relay.example.org/c/h_7q2mx4kdhw3ra5ntj6bzyfe2lu",
                "ws://192.168.1.20:7391/chamber",
                "ws://127.0.0.1:7391/chamber",
            ]
        );
        // Every plain address is one a client will connect to.
        for address in addresses.iter().filter(|a| a.starts_with("ws://")) {
            let url = reqwest::Url::parse(address).unwrap();
            let ip: IpAddr = url.host_str().unwrap().parse().unwrap();
            assert!(allows_plain(ip, Carrying::Noise), "{address}");
        }
    }

    #[test]
    fn a_listener_on_every_interface_is_offered_as_this_mac_and_nothing_twice() {
        let host: HostId = "h_7q2mx4kdhw3ra5ntj6bzyfe2lu".into();
        let network: Vec<IpAddr> = vec!["192.168.1.20".parse().unwrap()];
        assert_eq!(
            invite_addresses("0.0.0.0:7391".parse().unwrap(), &network, &[], &host),
            [
                "ws://192.168.1.20:7391/chamber",
                "ws://127.0.0.1:7391/chamber"
            ]
        );
        assert_eq!(
            invite_addresses("192.168.1.20:7391".parse().unwrap(), &network, &[], &host),
            ["ws://192.168.1.20:7391/chamber"]
        );
    }
}
