//! What a QR code and an invitation's link give a new device (spec 5.3, 10.3, decision 0136):
//! the org's address, its signing key's fingerprint, and an enrolment code, as one link.
//!
//! ```text
//! scribant://enrol?address=scribant.example.com&fingerprint=<64 hex>&code=7K3QD-M0XWE-4RT9B-HZ2NV
//! ```
//!
//! Links are written with the scheme `scribant`, the product's name (decision 0161). Links that
//! begin `coldline://enrol?`, written before the name changed, are still read.
//!
//! The same link is shown as a QR code by a device adding another, and sent as an invitation,
//! where opening it opens the app with everything filled in. It arrives from a camera or from
//! another app, so it is read strictly: the three fields once each and nothing else, in
//! characters that need no escaping, and at most [`MAX_LINK_LEN`] bytes.
//!
//! The fingerprint lets the app check, before it sends the code, that the server holds the
//! key the link names, as it checks the fingerprint a person confirms by eye (decision 0011).

use std::fmt;

use crate::enrolment::EnrolmentCode;

/// The link's beginning.
const PREFIX: &str = "scribant://enrol?";

/// The beginning of a link written before the product was renamed, still read.
const OLD_PREFIX: &str = "coldline://enrol?";

/// What follows `prefix` at the start of `text`, if it begins with it in any case: the scheme
/// and the host are case-insensitive in a URL.
fn after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let (head, rest) = text.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(rest)
}

/// The longest link read: well beyond the longest real one, which is under 400 bytes.
pub const MAX_LINK_LEN: usize = 512;

/// The longest host name (RFC 1035).
const MAX_HOST_LEN: usize = 253;

/// The longest label of a host name.
const MAX_LABEL_LEN: usize = 63;

/// An org's address, its fingerprint and a code, as a new device is given them.
#[derive(Clone, PartialEq, Eq)]
pub struct EnrolmentLink {
    address: String,
    fingerprint: [u8; 32],
    code: EnrolmentCode,
}

/// Text that is not an enrolment link.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not an enrolment link")]
pub struct InvalidLink;

impl EnrolmentLink {
    /// A link for `code` at `address`, whose org's key has `fingerprint`.
    ///
    /// # Errors
    /// If `address` is not a host name, with a port or without.
    pub fn new(
        address: &str,
        fingerprint: [u8; 32],
        code: EnrolmentCode,
    ) -> Result<Self, InvalidLink> {
        Ok(Self {
            address: read_address(address)?,
            fingerprint,
            code,
        })
    }

    /// Reads a link, as a camera or another app gave it.
    ///
    /// # Errors
    /// If `text` is not a link of this form.
    pub fn parse(text: &str) -> Result<Self, InvalidLink> {
        if text.len() > MAX_LINK_LEN {
            return Err(InvalidLink);
        }
        let query = after(text, PREFIX)
            .or_else(|| after(text, OLD_PREFIX))
            .ok_or(InvalidLink)?;
        let (mut address, mut fingerprint, mut code) = (None, None, None);
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=').ok_or(InvalidLink)?;
            let slot = match name {
                "address" => &mut address,
                "fingerprint" => &mut fingerprint,
                "code" => &mut code,
                _ => return Err(InvalidLink),
            };
            if slot.replace(value).is_some() {
                return Err(InvalidLink);
            }
        }
        let (Some(address), Some(fingerprint), Some(code)) = (address, fingerprint, code) else {
            return Err(InvalidLink);
        };
        Ok(Self {
            address: read_address(address)?,
            fingerprint: read_fingerprint(fingerprint)?,
            code: EnrolmentCode::parse(code).map_err(|_| InvalidLink)?,
        })
    }

    /// The org's address: a host name in lower case, with its port if it is not 443.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The fingerprint of the org's signing key.
    #[must_use]
    pub const fn fingerprint(&self) -> &[u8; 32] {
        &self.fingerprint
    }

    /// The fingerprint in lower-case hex, as `PublicKey::fingerprint_hex` gives it.
    #[must_use]
    pub fn fingerprint_hex(&self) -> String {
        hex(&self.fingerprint)
    }

    /// The enrolment code.
    #[must_use]
    pub const fn code(&self) -> &EnrolmentCode {
        &self.code
    }
}

/// The link itself, with the code in it: show it only to the person it is for.
impl fmt::Display for EnrolmentLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{PREFIX}address={}&fingerprint={}&code={}",
            self.address,
            hex(&self.fingerprint),
            self.code
        )
    }
}

/// Without the code, which must not reach a log.
impl fmt::Debug for EnrolmentLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnrolmentLink")
            .field("address", &self.address)
            .field("fingerprint", &hex(&self.fingerprint))
            .finish_non_exhaustive()
    }
}

fn hex(bytes: &[u8; 32]) -> String {
    use fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// A host name of letters, digits and hyphens in dotted labels, or an IPv4 address, with an
/// optional port; in lower case, without `:443`.
fn read_address(text: &str) -> Result<String, InvalidLink> {
    let (host, port) = match text.rsplit_once(':') {
        Some((host, port)) => {
            let digits =
                !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit());
            let port = digits
                .then(|| port.parse::<u16>().ok())
                .flatten()
                .filter(|p| *p != 0)
                .ok_or(InvalidLink)?;
            (host, Some(port))
        }
        None => (text, None),
    };
    let labels_ok = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= MAX_LABEL_LEN
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    });
    if host.is_empty() || host.len() > MAX_HOST_LEN || !labels_ok {
        return Err(InvalidLink);
    }
    let host = host.to_ascii_lowercase();
    Ok(match port {
        Some(port) if port != 443 => format!("{host}:{port}"),
        _ => host,
    })
}

fn read_fingerprint(text: &str) -> Result<[u8; 32], InvalidLink> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return Err(InvalidLink);
    }
    let mut out = [0u8; 32];
    for (i, [high, low]) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let high = nibble(*high).ok_or(InvalidLink)?;
        let low = nibble(*low).ok_or(InvalidLink)?;
        out[i] = high << 4 | low;
    }
    Ok(out)
}

const fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const CODE: &str = "7K3QD-M0XWE-4RT9B-HZ2NV";
    const FINGERPRINT: &str = "3f9a62c108d47be5a1c055f29e37d4b83f9a62c108d47be5a1c055f29e37d4b8";

    fn link(address: &str) -> String {
        format!("scribant://enrol?address={address}&fingerprint={FINGERPRINT}&code={CODE}")
    }

    #[test]
    fn a_link_reads_back_as_it_was_written() {
        let read = EnrolmentLink::parse(&link("scribant.example.com")).unwrap();
        assert_eq!(read.address(), "scribant.example.com");
        assert_eq!(read.fingerprint_hex(), FINGERPRINT);
        assert_eq!(read.code().to_string(), CODE);
        assert_eq!(read.to_string(), link("scribant.example.com"));
        assert_eq!(EnrolmentLink::parse(&read.to_string()).unwrap(), read);
    }

    #[test]
    fn the_fields_come_in_any_order_and_case_is_forgiven_where_urls_forgive_it() {
        let shuffled = format!(
            "SCRIBANT://ENROL?code={}&address=Scribant.Example.com:443&fingerprint={}",
            CODE.to_lowercase(),
            FINGERPRINT.to_uppercase()
        );
        let read = EnrolmentLink::parse(&shuffled).unwrap();
        assert_eq!(read.to_string(), link("scribant.example.com"));
        let ported = EnrolmentLink::parse(&link("127.0.0.1:8444")).unwrap();
        assert_eq!(ported.address(), "127.0.0.1:8444");
    }

    #[test]
    fn a_link_from_before_the_rename_is_read_and_written_anew() {
        let old = format!(
            "coldline://enrol?address=scribant.example.com&fingerprint={FINGERPRINT}&code={CODE}"
        );
        let read = EnrolmentLink::parse(&old).unwrap();
        assert_eq!(read.to_string(), link("scribant.example.com"));
        let shouted = format!(
            "SCRIBANT://ENROL?address=scribant.example.com&fingerprint={FINGERPRINT}&code={CODE}"
        );
        assert_eq!(EnrolmentLink::parse(&shouted).unwrap(), read);
    }

    #[test]
    fn anything_else_is_refused() {
        for bad in [
            String::new(),
            "scribant://enrol?".to_owned(),
            format!("https://enrol?address=a.example&fingerprint={FINGERPRINT}&code={CODE}"),
            format!("scribant://join?address=a.example&fingerprint={FINGERPRINT}&code={CODE}"),
            // A field missing, repeated or unknown.
            format!("scribant://enrol?address=a.example&code={CODE}"),
            format!("{}&code={CODE}", link("a.example")),
            format!("{}&next=https://evil.example", link("a.example")),
            // An address with a path, a user, a space, escapes or a bad port.
            link("a.example/x"),
            link("ada@a.example"),
            link("a example"),
            link("a%2eexample"),
            link("a.example:0"),
            link("a.example:65536"),
            link("a.example:"),
            link("-a.example"),
            link("a..example"),
            link(&"a".repeat(64)),
            // A fingerprint too short, or not hex; a code that is not one.
            format!(
                "scribant://enrol?address=a.example&fingerprint={}&code={CODE}",
                &FINGERPRINT[1..]
            ),
            format!(
                "scribant://enrol?address=a.example&fingerprint={}g&code={CODE}",
                &FINGERPRINT[1..]
            ),
            format!("scribant://enrol?address=a.example&fingerprint={FINGERPRINT}&code=7K3QD"),
            format!("{}{}", link("a.example"), " ".repeat(MAX_LINK_LEN)),
        ] {
            assert_eq!(EnrolmentLink::parse(&bad), Err(InvalidLink), "{bad:?}");
        }
    }

    #[test]
    fn debug_hides_the_code() {
        let read = EnrolmentLink::parse(&link("a.example")).unwrap();
        let shown = format!("{read:?}");
        assert!(!shown.contains("7K3QD"), "{shown}");
        assert!(shown.contains("a.example"));
    }
}
