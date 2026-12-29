//! Which addresses the preview fetcher may reach (decision 0055): `http` and `https` on their
//! own ports, with no user name or password, at a host whose every address is public.
//!
//! A preview is fetched for whatever link someone writes, so the fetcher must never become a way
//! to reach the server's own network: its loopback, private ranges, cloud metadata services or
//! anything else not on the public internet. The check is made on the addresses the connection
//! will use, after the name is resolved, so a name that resolves to a private address, now or
//! after a redirect, is refused too.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

/// Why an address is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refused {
    /// Not `http` or `https`.
    #[error("only http and https links have previews")]
    Scheme,
    /// A port other than the scheme's own.
    #[error("only the standard ports are fetched")]
    Port,
    /// A user name or password in the address.
    #[error("addresses with credentials are not fetched")]
    Credentials,
    /// No host, or one that is not a public address.
    #[error("the address is not on the public internet")]
    NotPublic,
}

/// Checks an address before it is fetched. A host given as a name is checked again once it is
/// resolved ([`is_public`]).
///
/// # Errors
/// [`Refused`] if the address may not be fetched.
pub(crate) fn check(url: &Url) -> Result<(), Refused> {
    match url.scheme() {
        "http" | "https" => {}
        _ => return Err(Refused::Scheme),
    }
    if url
        .port()
        .is_some_and(|p| Some(p) != default_port(url.scheme()))
    {
        return Err(Refused::Port);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Refused::Credentials);
    }
    match url.host() {
        Some(Host::Ipv4(ip)) if is_public(IpAddr::V4(ip)) => Ok(()),
        Some(Host::Ipv6(ip)) if is_public(IpAddr::V6(ip)) => Ok(()),
        Some(Host::Domain(name)) if !is_local_name(name) => Ok(()),
        _ => Err(Refused::NotPublic),
    }
}

const fn default_port(scheme: &str) -> Option<u16> {
    match scheme.as_bytes() {
        b"http" => Some(80),
        b"https" => Some(443),
        _ => None,
    }
}

/// Names that are never public, whatever they resolve to.
fn is_local_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    !name.contains('.')
        || [
            "localhost",
            "local",
            "internal",
            "home.arpa",
            "lan",
            "intranet",
            "corp",
        ]
        .iter()
        .any(|suffix| name == *suffix || name.ends_with(&format!(".{suffix}")))
}

/// Whether `ip` is on the public internet: not loopback, private, link-local, shared, reserved,
/// documentation, benchmarking, multicast or unspecified, and for IPv6, none of those through
/// a mapped, translated or tunnelled IPv4 address either.
pub(crate) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let refused = a == 0                                  // "this network"
        || a == 10                                        // private
        || a == 127                                       // loopback
        || (a == 100 && (64..128).contains(&b))           // shared address space (CGNAT)
        || (a == 169 && b == 254)                         // link-local, cloud metadata
        || (a == 172 && (16..32).contains(&b))            // private
        || (a == 192 && b == 0 && c == 0)                 // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2)                 // documentation
        || (a == 192 && b == 88 && c == 99)               // 6to4 relay anycast
        || (a == 192 && b == 168)                         // private
        || (a == 198 && (18..20).contains(&b))            // benchmarking
        || (a == 198 && b == 51 && c == 100)              // documentation
        || (a == 203 && b == 0 && c == 113)               // documentation
        || a >= 224; // multicast, reserved and broadcast
    !refused
}

/// The IPv4 address carried in two segments of an IPv6 one.
fn v4_in(high: u16, low: u16) -> Ipv4Addr {
    let [a, b] = high.to_be_bytes();
    let [c, d] = low.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let s = ip.segments();
    // NAT64 (64:ff9b::/96 and 64:ff9b:1::/48) carries an IPv4 address in its last 32 bits.
    if s[0] == 0x64 && s[1] == 0xff9b && (s[2..6] == [0, 0, 0, 0] || s[2] == 1) {
        let v4 = v4_in(s[6], s[7]);
        return s[2] == 0 && is_public_v4(v4);
    }
    // 6to4 (2002::/16) carries one in bits 16 to 48.
    if s[0] == 0x2002 {
        let v4 = v4_in(s[1], s[2]);
        return is_public_v4(v4);
    }
    let refused = ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || s[0..6] == [0, 0, 0, 0, 0, 0]           // IPv4-compatible, deprecated
        || (s[0] & 0xfe00) == 0xfc00               // unique local
        || (s[0] & 0xffc0) == 0xfe80               // link-local
        || (s[0] & 0xffc0) == 0xfec0               // site-local, deprecated
        || (s[0] == 0x2001 && s[1] == 0)           // Teredo
        || (s[0] == 0x2001 && s[1] == 0x0db8)      // documentation
        || (s[0] == 0x2001 && (s[1] & 0xfff0) == 0x0010) // ORCHID
        || (s[0] == 0x2001 && s[1] == 0x0002 && s[2] == 0) // benchmarking
        || s[0] == 0x0100 && s[1..4] == [0, 0, 0]  // discard-only
        || (s[0] & 0xe000) != 0x2000; // outside global unicast (2000::/3)
    !refused
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s)
            .unwrap_or_else(|_| Url::parse("about:blank").unwrap_or_else(|_| unreachable!()))
    }

    #[test]
    fn only_public_web_addresses_on_their_own_ports_are_fetched() {
        assert_eq!(check(&url("https://example.com/a?b#c")), Ok(()));
        assert_eq!(check(&url("http://example.com:80/")), Ok(()));
        assert_eq!(check(&url("https://93.184.215.14/")), Ok(()));
        for (bad, why) in [
            ("ftp://example.com/", Refused::Scheme),
            ("file:///etc/passwd", Refused::Scheme),
            ("https://example.com:8443/", Refused::Port),
            ("http://example.com:443/", Refused::Port),
            ("https://user:pw@example.com/", Refused::Credentials),
            ("http://localhost/", Refused::NotPublic),
            ("http://intranet/", Refused::NotPublic),
            ("http://printer.local/", Refused::NotPublic),
            ("http://db.internal./", Refused::NotPublic),
            ("http://127.0.0.1/", Refused::NotPublic),
            (
                "http://169.254.169.254/latest/meta-data/",
                Refused::NotPublic,
            ),
            ("http://[::1]/", Refused::NotPublic),
            ("http://[::ffff:10.0.0.1]/", Refused::NotPublic),
            ("http://0x7f000001/", Refused::NotPublic),
            ("http://2130706433/", Refused::NotPublic),
        ] {
            assert_eq!(check(&url(bad)), Err(why), "{bad}");
        }
    }

    #[test]
    fn private_and_reserved_ranges_are_not_public() {
        let public = ["8.8.8.8", "1.1.1.1", "2606:4700::1111", "2a00:1450::1"];
        let private = [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::127.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b:1::1",
            "2002:a00:1::",
            "2001::1",
            "2001:db8::1",
            "2001:10::1",
            "2001:2::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "100::1",
        ];
        for ip in public {
            assert!(
                is_public(ip.parse().unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))),
                "{ip}"
            );
        }
        for ip in private {
            assert!(
                !is_public(ip.parse().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))),
                "{ip}"
            );
        }
        assert!(is_public(
            "64:ff9b::808:808"
                .parse()
                .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
        ));
        assert!(is_public(
            "2002:808:808::"
                .parse()
                .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
        ));
    }
}
