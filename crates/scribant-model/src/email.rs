//! Email addresses, as Scribant accepts them (spec 4.8, 8.3).
//!
//! An outside address reaches Scribant from people who type it and, from step 5 of Phase 2,
//! from the SMTP gateway, so it is network input. Scribant accepts the common form only: a
//! dot-atom local part, `@`, and a domain name of letters, digits and hyphens. It refuses quoted
//! local parts, comments, IP literals and anything that is not ASCII. An accepted address is
//! normalised, trimmed and in lower case, so one address always has one spelling, and so one
//! external contact.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The longest address accepted (RFC 5321 4.5.3.1.3, a path of 256 octets less its brackets).
pub const MAX_ADDRESS_LEN: usize = 254;

/// The longest local part (RFC 5321 4.5.3.1.1).
pub const MAX_LOCAL_LEN: usize = 64;

/// The longest domain (RFC 1035 2.3.4, without a final dot).
pub const MAX_DOMAIN_LEN: usize = 253;

/// The longest label of a domain (RFC 1035 2.3.4).
const MAX_LABEL_LEN: usize = 63;

/// Why text is not an email address Scribant accepts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    /// Nothing but space.
    #[error("an email address cannot be empty")]
    Empty,
    /// Longer than [`MAX_ADDRESS_LEN`].
    #[error("an email address has at most {MAX_ADDRESS_LEN} characters")]
    TooLong,
    /// No `@`, or more than one.
    #[error("an email address has exactly one `@`")]
    At,
    /// The part before the `@` is empty, too long, or not dot-separated atoms.
    #[error(
        "the part before the `@` must be 1 to {MAX_LOCAL_LEN} letters, digits or {ATEXT_SYMBOLS}, with single dots between them"
    )]
    Local,
    /// The part after the `@` is not a domain name.
    #[error(
        "the part after the `@` must be a domain name, such as `example.com`, of at most {MAX_DOMAIN_LEN} characters"
    )]
    Domain,
}

/// The symbols an atom may hold besides letters and digits (RFC 5322 3.2.3).
const ATEXT_SYMBOLS: &str = "!#$%&'*+-/=?^_`{|}~";

/// An email address: normalised, so equal addresses are equal values.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EmailAddress {
    text: String,
    at: usize,
}

const fn is_atext(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'/'
                | b'='
                | b'?'
                | b'^'
                | b'_'
                | b'`'
                | b'{'
                | b'|'
                | b'}'
                | b'~'
        )
}

/// A dot-atom: atoms of `atext` with single dots between them (RFC 5322 3.2.3).
fn is_local(local: &str) -> bool {
    !local.is_empty()
        && local.len() <= MAX_LOCAL_LEN
        && local
            .split('.')
            .all(|atom| !atom.is_empty() && atom.bytes().all(is_atext))
}

/// A label: letters, digits and hyphens, not starting or ending with a hyphen.
fn is_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_LABEL_LEN
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        && bytes.first() != Some(&b'-')
        && bytes.last() != Some(&b'-')
}

/// A domain name of at least two labels, whose last is not all digits: so never an address
/// written without its brackets.
fn is_domain(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    domain.len() <= MAX_DOMAIN_LEN
        && labels.len() >= 2
        && labels.iter().all(|l| is_label(l))
        && labels
            .last()
            .is_some_and(|tld| !tld.bytes().all(|b| b.is_ascii_digit()))
}

impl EmailAddress {
    /// Reads an address: trimmed, then checked, then put in lower case.
    ///
    /// # Errors
    /// Why `text` is not an address Scribant accepts.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        if text.len() > MAX_ADDRESS_LEN {
            return Err(AddressError::TooLong);
        }
        let mut parts = text.split('@');
        let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(AddressError::At);
        };
        if !is_local(local) {
            return Err(AddressError::Local);
        }
        if !is_domain(domain) {
            return Err(AddressError::Domain);
        }
        // Both parts are ASCII now, so lower case changes no lengths.
        Ok(Self {
            text: text.to_ascii_lowercase(),
            at: local.len(),
        })
    }

    /// The address, normalised.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The part before the `@`.
    #[must_use]
    pub fn local(&self) -> &str {
        self.text.get(..self.at).unwrap_or_default()
    }

    /// The domain, after the `@`.
    #[must_use]
    pub fn domain(&self) -> &str {
        self.text.get(self.at + 1..).unwrap_or_default()
    }
}

impl fmt::Display for EmailAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl FromStr for EmailAddress {
    type Err = AddressError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for EmailAddress {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

impl<'de> Deserialize<'de> for EmailAddress {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn parse(text: &str) -> Result<String, AddressError> {
        EmailAddress::parse(text).map(|a| a.as_str().to_owned())
    }

    #[test]
    fn an_address_is_trimmed_and_lower_case() {
        let address = EmailAddress::parse("  Ada.Lovelace+Notes@Example.CO.uk \n").unwrap();
        assert_eq!(address.as_str(), "ada.lovelace+notes@example.co.uk");
        assert_eq!(address.local(), "ada.lovelace+notes");
        assert_eq!(address.domain(), "example.co.uk");
        assert_eq!(
            address,
            EmailAddress::parse("ada.lovelace+notes@example.co.uk").unwrap()
        );
    }

    #[test]
    fn every_atext_symbol_is_accepted() {
        let local = format!("a{ATEXT_SYMBOLS}z");
        assert_eq!(
            parse(&format!("{local}@example.com")).unwrap(),
            format!("{local}@example.com")
        );
    }

    #[test]
    fn the_at_is_needed_once() {
        assert_eq!(parse(""), Err(AddressError::Empty));
        assert_eq!(parse("   "), Err(AddressError::Empty));
        assert_eq!(parse("ada.example.com"), Err(AddressError::At));
        assert_eq!(parse("ada@bob@example.com"), Err(AddressError::At));
    }

    #[test]
    fn the_local_part_is_a_dot_atom() {
        for bad in [
            "@example.com",
            ".ada@example.com",
            "ada.@example.com",
            "ada..lovelace@example.com",
            "\"ada\"@example.com",
            "ada lovelace@example.com",
            "ada(comment)@example.com",
            "adà@example.com",
            "ada\\x@example.com",
        ] {
            assert_eq!(parse(bad), Err(AddressError::Local), "{bad}");
        }
        let longest = "a".repeat(MAX_LOCAL_LEN);
        assert!(parse(&format!("{longest}@example.com")).is_ok());
        assert_eq!(
            parse(&format!("{longest}a@example.com")),
            Err(AddressError::Local)
        );
    }

    #[test]
    fn the_domain_is_a_name_with_a_dot() {
        for bad in [
            "ada@",
            "ada@localhost",
            "ada@example.com.",
            "ada@.example.com",
            "ada@example..com",
            "ada@-example.com",
            "ada@example-.com",
            "ada@exa_mple.com",
            "ada@[192.168.0.1]",
            "ada@192.168.0.1",
            "ada@[IPv6:::1]",
            "ada@exämple.com",
        ] {
            assert_eq!(parse(bad), Err(AddressError::Domain), "{bad}");
        }
        assert!(parse("ada@xn--exmple-cua.com").is_ok());
        assert!(parse("ada@1.example.com").is_ok());
        let label = "a".repeat(MAX_LABEL_LEN);
        assert!(parse(&format!("ada@{label}.com")).is_ok());
        assert_eq!(
            parse(&format!("ada@{label}a.com")),
            Err(AddressError::Domain)
        );
    }

    #[test]
    fn length_is_limited() {
        // 64 + 1 + 189 = 254.
        let domain = format!(
            "{}.{}.{}.com",
            "a".repeat(61),
            "b".repeat(61),
            "c".repeat(61)
        );
        let at_limit = format!("{}@{domain}", "x".repeat(64));
        assert_eq!(at_limit.len(), 254);
        assert!(parse(&at_limit).is_ok());
        assert_eq!(
            parse(&format!("{}@{domain}", "x".repeat(65))),
            Err(AddressError::TooLong)
        );
        // A domain too long for an address is refused, if only by the address's limit.
        let huge = format!("a@{}.com", "b".repeat(300));
        assert_eq!(parse(&huge), Err(AddressError::TooLong));
    }

    #[test]
    fn parsing_a_normalised_address_gives_it_back() {
        let address = EmailAddress::parse("Grace@Example.org").unwrap();
        assert_eq!(EmailAddress::parse(address.as_str()).unwrap(), address);
        let json = serde_json::to_string(&address).unwrap();
        assert_eq!(json, "\"grace@example.org\"");
        assert_eq!(
            serde_json::from_str::<EmailAddress>(&json).unwrap(),
            address
        );
        assert!(serde_json::from_str::<EmailAddress>("\"nope\"").is_err());
    }
}
