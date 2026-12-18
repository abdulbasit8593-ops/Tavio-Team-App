//! Where a provider may send the server. A provider (or a compromised answer) hands back addresses; none of them may
//! lead into the server's own network or to an endless file. Every address goes through `check_url`, every name is
//! resolved by a resolver that drops non-public addresses, every redirect hop is checked again, and a download is cut
//! off at a byte limit while it streams.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{LOCATION, RETRY_AFTER};
use reqwest::{redirect, Client, Method, Url};
use serde_json::Value;
use tokio::io::AsyncWriteExt;

use crate::guard::Keyed;
use crate::{FetchMax, OutFile, OutKind, ProviderError};

/// Connect and headers.
const HEAD_LIMIT: Duration = Duration::from_secs(30);
/// A whole download.
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(600);
/// Redirect hops followed by hand.
pub const MAX_HOPS: usize = 3;

/// Which addresses a provider may name. `local_ok` (development and the stand-in only) lets loopback through, and
/// `http` with it. `hosts`: lower-case host endings; empty means any public host.
#[derive(Clone, Debug, PartialEq)]
pub struct UrlRule {
    pub local_ok: bool,
    pub hosts: Vec<String>,
}

impl UrlRule {
    /// Reads `options["download_hosts"]` (an array of host endings).
    pub fn from_options(options: &Value, local_ok: bool) -> UrlRule {
        let hosts = options["download_hosts"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|h| h.trim().trim_start_matches('.').trim_end_matches('.').to_ascii_lowercase())
                    .filter(|h| !h.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        UrlRule { local_ok, hosts }
    }
}

fn bad(why: &str) -> ProviderError {
    ProviderError::BadUrl(why.to_string())
}

/// The IPv4 address a mapped / embedded form stands for: IPv4-mapped (`::ffff:a.b.c.d`), IPv4-compatible (`::a.b.c.d`),
/// NAT64 (`64:ff9b::/96`) and 6to4 (`2002::/16`).
fn embedded_v4(v6: &Ipv6Addr) -> Option<Ipv4Addr> {
    let s = v6.segments();
    let o = v6.octets();
    let v4 = |a: usize| Ipv4Addr::new(o[a], o[a + 1], o[a + 2], o[a + 3]);
    if s[..5] == [0, 0, 0, 0, 0] && (s[5] == 0xffff || (s[5] == 0 && !(s[6] == 0 && s[7] <= 1))) {
        Some(v4(12))
    } else if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        Some(v4(12))
    } else if s[0] == 0x2002 {
        Some(v4(2))
    } else {
        None
    }
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || embedded_v4(&v6).is_some_and(|v4| v4.is_loopback()),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || o[0] == 0 // 0.0.0.0/8 "this network"
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 shared address space
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 protocol assignments
        || (o[0] == 192 && o[1] == 0 && o[2] == 2) // 192.0.2.0/24 documentation
        || (o[0] == 198 && o[1] == 51 && o[2] == 100) // 198.51.100.0/24 documentation
        || (o[0] == 203 && o[1] == 0 && o[2] == 113) // 203.0.113.0/24 documentation
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // 198.18.0.0/15 benchmarking
        || o[0] >= 240) // 240.0.0.0/4 reserved
}

/// A globally routable address: not loopback, private, link-local, unspecified, multicast, broadcast, documentation,
/// carrier-grade NAT, reserved, IPv6 unique-local / link-local / site-local. Mapped and embedded IPv4 forms are judged
/// as the IPv4 address inside.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = embedded_v4(&v6) {
                return public_v4(v4);
            }
            let s = v6.segments();
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // fc00::/7 unique local
                || (s[0] & 0xffc0) == 0xfe80 // fe80::/10 link local
                || (s[0] & 0xffc0) == 0xfec0 // fec0::/10 site local (deprecated)
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x2001 && s[1] == 0) // 2001::/32 Teredo (reaches an IPv4 host through a relay)
                || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1) // 64:ff9b:1::/48 NAT64 for local use
                || (s[0] == 0x100 && s[1..4] == [0, 0, 0]) // 100::/64 discard
                || (s[..4] == [0, 0, 0, 0] && s[4] == 0xffff && s[5] == 0)) // ::ffff:0:a.b.c.d IPv4-translated
        }
    }
}

/// `is_public`, or loopback when `local_ok`.
fn allowed(ip: IpAddr, local_ok: bool) -> bool {
    is_public(ip) || (local_ok && is_loopback(ip))
}

fn name_is_loopback(host: &str) -> bool {
    let h = host.trim_end_matches('.');
    h == "localhost" || h.ends_with(".localhost")
}

/// Checks an address a provider gave. `Err(BadUrl(why))`: `why` is a fixed sentence and never repeats any part of the
/// address (a signed query is a secret).
pub fn check_url(raw: &str, rule: &UrlRule) -> Result<Url, ProviderError> {
    let url = Url::parse(raw).map_err(|_| bad("the provider gave an address that is not a URL"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad("the provider gave an address with a user name or password"));
    }
    let host = url.host().ok_or_else(|| bad("the provider gave an address with no host"))?;
    let (loopback, name) = match &host {
        url::Host::Ipv4(v4) => (is_loopback(IpAddr::V4(*v4)), None),
        url::Host::Ipv6(v6) => (is_loopback(IpAddr::V6(*v6)), None),
        url::Host::Domain(d) => (name_is_loopback(d), Some(d.trim_end_matches('.').to_ascii_lowercase())),
    };
    match url.scheme() {
        "https" => {}
        "http" if rule.local_ok && loopback => {}
        _ => return Err(bad("the provider gave an address that is not https")),
    }
    let inside = match &host {
        url::Host::Ipv4(v4) => !allowed(IpAddr::V4(*v4), rule.local_ok),
        url::Host::Ipv6(v6) => !allowed(IpAddr::V6(*v6), rule.local_ok),
        url::Host::Domain(_) => loopback && !rule.local_ok,
    };
    if inside {
        return Err(bad("the provider gave an address inside a private network"));
    }
    if !rule.hosts.is_empty() && !(rule.local_ok && loopback) {
        let ok = name.as_deref().is_some_and(|n| rule.hosts.iter().any(|h| n == h || n.ends_with(&format!(".{h}"))));
        if !ok {
            return Err(bad("the provider gave an address on a host that is not allowed"));
        }
    }
    Ok(url)
}

/// Drops every resolved address that is not allowed; a name with none left fails.
struct CheckingResolver {
    local_ok: bool,
}

fn keep_allowed(found: Vec<SocketAddr>, local_ok: bool) -> Vec<SocketAddr> {
    found.into_iter().filter(|a| allowed(a.ip(), local_ok)).collect()
}

impl Resolve for CheckingResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let local_ok = self.local_ok;
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let kept = keep_allowed(found, local_ok);
            if kept.is_empty() {
                return Err("the name has no public address".into());
            }
            Ok(Box::new(kept.into_iter()) as Addrs)
        })
    }
}

/// A client with no credentials, no automatic redirects, no proxy (a proxy would resolve names itself) and the
/// checking resolver. An address literal never reaches the resolver: `check_url` judges those.
pub fn plain_client(rule: &UrlRule) -> Result<Client, String> {
    Client::builder()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .connect_timeout(HEAD_LIMIT)
        .dns_resolver(Arc::new(CheckingResolver { local_ok: rule.local_ok }))
        .build()
        .map_err(|_| "could not set up the provider connection".to_string())
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme() && a.host_str() == b.host_str() && a.port_or_known_default() == b.port_or_known_default()
}

fn net(e: reqwest::Error) -> ProviderError {
    ProviderError::Network(e.without_url().to_string())
}

fn io_fail() -> ProviderError {
    ProviderError::Other("could not write the download".to_string())
}

fn status_error(r: &reqwest::Response) -> ProviderError {
    let status = r.status().as_u16();
    let retry_after = r.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<u64>().ok()).map(Duration::from_secs);
    match status {
        429 | 502 | 503 | 504 => ProviderError::Busy { retry_after },
        401 | 403 => ProviderError::Auth,
        n => ProviderError::Http { status: n, message: format!("the provider answered {n}") },
    }
}

/// Streams `url` to `dest`. `api`: the keyed client and its origin, used for the first hop only when `url` is on that
/// origin (that host is the manager's own configuration, so `rule.hosts` does not apply to it; the other checks do).
/// On a laptop that first hop goes through the key guard, which hands a redirect back as it is: the hop after it goes
/// straight to its host, with no key and not through the guard.
/// Every hop is checked with `check_url` (at most `MAX_HOPS` redirects); a `Content-Length` above `max_bytes` is refused
/// at once and the bytes are counted while they stream, so a missing or false length changes nothing. On any error the
/// partial file is removed.
pub async fn download(plain: &Client, api: Option<(&Keyed, &Url)>, url: &str, dest: &Path, rule: &UrlRule, max_bytes: u64) -> Result<(), ProviderError> {
    let result = match tokio::time::timeout(DOWNLOAD_LIMIT, fetch(plain, api, url, dest, rule, max_bytes)).await {
        Ok(r) => r,
        Err(_) => Err(ProviderError::Network("the provider did not answer in time".to_string())),
    };
    if result.is_err() {
        let _ = tokio::fs::remove_file(dest).await;
    }
    result
}

async fn fetch(plain: &Client, api: Option<(&Keyed, &Url)>, url: &str, dest: &Path, rule: &UrlRule, max_bytes: u64) -> Result<(), ProviderError> {
    let mut current = check_url(url, rule)?;
    let mut hop = 0;
    let api_rule = UrlRule { local_ok: rule.local_ok, hosts: Vec::new() };
    let mut resp = loop {
        let keyed = match api {
            Some((client, origin)) if hop == 0 && same_origin(&current, origin) => Some(client),
            _ => None,
        };
        let r = match keyed {
            Some(keyed) => {
                // the provider's own host: only the address checks apply, not the narrowing list
                check_url(current.as_str(), &api_rule)?;
                keyed.send(keyed.request(Method::GET, current.clone()), HEAD_LIMIT).await?
            }
            None => match tokio::time::timeout(HEAD_LIMIT, plain.get(current.clone()).send()).await {
                Ok(r) => r.map_err(net)?,
                Err(_) => return Err(ProviderError::Network("the provider did not answer in time".to_string())),
            },
        };
        if r.status().is_redirection() {
            if hop >= MAX_HOPS {
                return Err(ProviderError::Other("the provider redirected too many times".to_string()));
            }
            let loc = r
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| ProviderError::Other("the provider redirected without a place".to_string()))?;
            let next = current.join(loc).map_err(|_| ProviderError::Other("the provider gave a bad redirect".to_string()))?;
            current = check_url(next.as_str(), rule)?;
            hop += 1;
            continue;
        }
        if !r.status().is_success() {
            return Err(status_error(&r));
        }
        break r;
    };
    let expected = resp.content_length();
    if expected.is_some_and(|e| e > max_bytes) {
        return Err(ProviderError::TooLarge { limit: max_bytes });
    }
    let mut file = tokio::fs::File::create(dest).await.map_err(|_| io_fail())?;
    let mut got: u64 = 0;
    while let Some(chunk) = resp.chunk().await.map_err(net)? {
        got += chunk.len() as u64;
        if got > max_bytes {
            return Err(ProviderError::TooLarge { limit: max_bytes });
        }
        file.write_all(&chunk).await.map_err(|_| io_fail())?;
    }
    file.flush().await.map_err(|_| io_fail())?;
    if expected.is_some_and(|e| e != got) {
        return Err(ProviderError::Network("the download ended early".to_string()));
    }
    Ok(())
}

/// Downloads every file to `dest_dir/<n>.mp4` (a video, at most `max.video_bytes`), `dest_dir/<n>.img` (a result
/// picture) or `dest_dir/<n>.jpg` (a last frame; both at most `max.image_bytes`), n = the file's place in `files`, as
/// `Provider::fetch_outputs` describes: a failed video or picture fails the call and removes every file; a failed last
/// frame is logged (never with its address) and skipped.
pub(crate) async fn fetch_files(
    plain: &Client,
    api: Option<(&Keyed, &Url)>,
    files: &[OutFile],
    dest_dir: &Path,
    rule: &UrlRule,
    max: &FetchMax,
) -> Result<Vec<(OutFile, PathBuf)>, ProviderError> {
    tokio::fs::create_dir_all(dest_dir).await.map_err(|_| ProviderError::Other("could not make the download folder".to_string()))?;
    let mut made: Vec<(OutFile, PathBuf)> = Vec::new();
    for (n, file) in files.iter().enumerate() {
        let (name, limit) = match file.kind {
            OutKind::Video => (format!("{n}.mp4"), max.video_bytes),
            OutKind::Image => (format!("{n}.img"), max.image_bytes),
            OutKind::LastFrame => (format!("{n}.jpg"), max.image_bytes),
        };
        let dest = dest_dir.join(name);
        match (download(plain, api, &file.url, &dest, rule, limit).await, file.kind) {
            (Ok(()), _) => made.push((file.clone(), dest)),
            (Err(e), OutKind::LastFrame) => {
                // a last frame is a bonus: its trouble never costs the paid video
                tracing::warn!("a last frame could not be fetched and is skipped: {e}");
                let _ = tokio::fs::remove_file(&dest).await;
            }
            (Err(e), OutKind::Video | OutKind::Image) => {
                let _ = tokio::fs::remove_file(&dest).await;
                for (_, p) in &made {
                    let _ = tokio::fs::remove_file(p).await;
                }
                return Err(e);
            }
        }
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sock(ip: &str) -> SocketAddr {
        SocketAddr::new(ip.parse().unwrap(), 0)
    }

    #[test]
    fn the_resolver_filter_keeps_public_addresses_only() {
        let all = vec![sock("127.0.0.1"), sock("::1"), sock("10.0.0.1"), sock("169.254.169.254"), sock("::ffff:192.168.1.1"), sock("93.184.216.34")];
        assert_eq!(keep_allowed(all.clone(), false), vec![sock("93.184.216.34")]);
        assert_eq!(keep_allowed(all, true), vec![sock("127.0.0.1"), sock("::1"), sock("93.184.216.34")]);
    }

    #[test]
    fn embedded_forms_are_judged_by_the_address_inside() {
        for bad in ["::ffff:127.0.0.1", "::ffff:10.0.0.1", "::10.0.0.1", "64:ff9b::a00:1", "2002:a00:1::1", "::", "::1", "fe80::1", "fd00::1", "fec0::1", "ff02::1", "2001:db8::1"] {
            assert!(!is_public(bad.parse().unwrap()), "{bad}");
        }
        for good in ["8.8.8.8", "93.184.216.34", "2606:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808", "2002:808:808::1"] {
            assert!(is_public(good.parse().unwrap()), "{good}");
        }
        for bad in [
            "0.1.2.3", "10.0.0.1", "172.16.0.1", "172.31.255.255", "192.168.1.1", "100.64.0.1", "100.127.255.255", "169.254.1.1", "198.18.0.1", "192.0.2.1",
            "198.51.100.1", "203.0.113.1", "224.0.0.1", "240.0.0.1", "255.255.255.255", "192.0.0.1",
        ] {
            assert!(!is_public(bad.parse().unwrap()), "{bad}");
        }
        for good in ["172.15.0.1", "172.32.0.1", "100.63.0.1", "100.128.0.1", "198.20.0.1", "192.0.1.1"] {
            assert!(is_public(good.parse().unwrap()), "{good}");
        }
    }

    #[test]
    fn teredo_nat64_local_discard_and_translated_forms_are_not_public() {
        for bad in [
            "2001::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2", // Teredo
            "64:ff9b:1::a00:1",
            "64:ff9b:1::808:808", // NAT64 local use, whatever the inner address
            "64:ff9b:1:ffff::1",
            "100::1",
            "100::ffff:ffff:ffff:ffff", // discard
            "::ffff:0:808:808",
            "::ffff:0:a00:1",
            "::ffff:0:7f00:1", // IPv4-translated
        ] {
            assert!(!is_public(bad.parse().unwrap()), "{bad}");
            // and they are no loopback: development does not let them through either
            assert!(!allowed(bad.parse().unwrap(), true), "{bad}");
        }
        // the neighbours stay public
        for good in ["2001:1::1", "2001:4860:4860::8888", "64:ff9b:2::1", "100:0:0:1::1", "101::1", "::fffe:0:808:808"] {
            assert!(is_public(good.parse().unwrap()), "{good}");
        }
        // in an address and behind a name alike
        let rule = UrlRule { local_ok: false, hosts: Vec::new() };
        for bad in ["https://[2001::1]/a.mp4", "https://[64:ff9b:1::808:808]/a.mp4", "https://[100::1]/a.mp4", "https://[::ffff:0:808:808]/a.mp4"] {
            assert!(matches!(check_url(bad, &rule), Err(ProviderError::BadUrl(_))), "{bad}");
        }
        assert_eq!(keep_allowed(vec![sock("2001::1"), sock("100::1"), sock("8.8.8.8")], false), vec![sock("8.8.8.8")]);
    }
}
