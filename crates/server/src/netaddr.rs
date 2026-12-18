//! Which network address a request really comes from, and how addresses are grouped for the sign-in limit.

use std::net::{IpAddr, Ipv6Addr};

use ipnet::{IpNet, Ipv6Net};

/// The address a request counts under. The peer itself, unless the peer is one of our own proxies (`trusted`);
/// only then is `X-Forwarded-For` read, from the right: the first entry that is a valid address and not one of our
/// proxies is the client (entries further left were written by the client and are never believed). When the header
/// holds no such entry, the proxy's own address is used.
pub fn client_ip(peer: IpAddr, forwarded_for: Option<&str>, trusted: &[IpNet]) -> IpAddr {
    let peer = peer.to_canonical();
    let is_trusted = |ip: &IpAddr| trusted.iter().any(|n| n.contains(ip));
    if !is_trusted(&peer) {
        return peer;
    }
    forwarded_for
        .into_iter()
        .flat_map(|h| h.rsplit(','))
        .filter_map(|e| e.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
        .find(|ip| !is_trusted(ip))
        .unwrap_or(peer)
}

/// What a client is limited as: an IPv4 address itself, an IPv6 address's /64 (one household or hosting plan owns a
/// whole /64, so counting single IPv6 addresses would let one machine dodge the limit by hopping inside it).
pub fn bucket(ip: IpAddr) -> IpNet {
    match ip.to_canonical() {
        IpAddr::V4(v4) => IpNet::from(IpAddr::V4(v4)),
        IpAddr::V6(v6) => IpNet::V6(Ipv6Net::new(v6, 64).expect("64 is a valid prefix").trunc()),
    }
}

/// The text a bucket is stored under: the network's first address (`2001:db8:1:2::` for a /64, the address for IPv4).
pub fn bucket_key(ip: IpAddr) -> String {
    match bucket(ip) {
        IpNet::V4(n) => n.addr().to_string(),
        IpNet::V6(n) => Ipv6Addr::from(n.network()).to_string(),
    }
}
