//! Reading the TXT records a mail domain publishes: DKIM and DMARC tag lists (RFC 6376 3.2,
//! RFC 7489 6.4) and SPF records (RFC 7208 4.6). They come from DNS, which anyone may answer
//! for a domain they hold, so they are read strictly, with limits, and fuzzed.

/// The longest record read; longer ones are refused.
pub(crate) const MAX_RECORD: usize = 8192;

/// The most tags or terms in one record.
pub(crate) const MAX_TERMS: usize = 64;

/// Why a record could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum RecordError {
    /// Longer than [`MAX_RECORD`], or more than [`MAX_TERMS`] tags or terms.
    #[error("the record is too long")]
    TooLong,
    /// A tag with no `=`.
    #[error("{0:?} is not a tag=value pair")]
    NoEquals(String),
    /// A tag's name is not a letter followed by letters, digits and `_`.
    #[error("{0:?} is not a tag name")]
    BadName(String),
    /// A value holds a character a tag's value may not.
    #[error("the value of {0:?} holds a character it may not")]
    BadValue(String),
    /// The same tag twice.
    #[error("the tag {0:?} appears twice")]
    Duplicate(String),
    /// Not an SPF record: it does not start with `v=spf1`.
    #[error("not an SPF record")]
    NotSpf,
    /// An SPF term that is not a mechanism or modifier.
    #[error("{0:?} is not an SPF mechanism or modifier")]
    BadTerm(String),
}

const fn is_fws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn trim_fws(s: &str) -> &str {
    s.trim_matches(is_fws)
}

/// Reads a tag list, as DKIM keys and DMARC policies publish: `name=value` pairs split by `;`,
/// with optional spaces around each part, names case-sensitive and never repeated. Empty parts,
/// such as after a final `;`, are passed over. Values keep their inner spaces.
///
/// # Errors
/// If the record is too long or any part is not a well-formed tag.
pub(crate) fn tag_list(text: &str) -> Result<Vec<(String, String)>, RecordError> {
    if text.len() > MAX_RECORD {
        return Err(RecordError::TooLong);
    }
    let mut tags: Vec<(String, String)> = Vec::new();
    for spec in text.split(';') {
        let spec = trim_fws(spec);
        if spec.is_empty() {
            continue;
        }
        if tags.len() == MAX_TERMS {
            return Err(RecordError::TooLong);
        }
        let (name, value) = spec
            .split_once('=')
            .ok_or_else(|| RecordError::NoEquals(spec.to_owned()))?;
        let (name, value) = (trim_fws(name), trim_fws(value));
        let mut chars = name.chars();
        let name_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !name_ok {
            return Err(RecordError::BadName(name.to_owned()));
        }
        // VALCHAR (%x21-3A / %x3C-7E) and folding white space.
        if !value
            .chars()
            .all(|c| is_fws(c) || (c.is_ascii_graphic() && c != ';'))
        {
            return Err(RecordError::BadValue(name.to_owned()));
        }
        if tags.iter().any(|(n, _)| n == name) {
            return Err(RecordError::Duplicate(name.to_owned()));
        }
        tags.push((name.to_owned(), value.to_owned()));
    }
    Ok(tags)
}

/// The value of `name` among `tags`.
#[must_use]
pub(crate) fn tag<'a>(tags: &'a [(String, String)], name: &str) -> Option<&'a str> {
    tags.iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

/// Whether a TXT record is an SPF record: it starts with `v=spf1`, then a space or nothing
/// (RFC 7208 4.5). Other TXT records at the same name are passed over.
#[must_use]
pub(crate) fn is_spf(text: &str) -> bool {
    let start = text
        .get(..6)
        .is_some_and(|v| v.eq_ignore_ascii_case("v=spf1"));
    start && text[6..].chars().next().is_none_or(|c| c == ' ')
}

/// Whether a TXT record is a DMARC record: its first tag is `v=DMARC1` (RFC 7489 6.4). Other
/// TXT records at the same name are passed over.
#[must_use]
pub(crate) fn is_dmarc(text: &str) -> bool {
    let first = text.split(';').next().map(trim_fws).unwrap_or_default();
    first
        .split_once('=')
        .is_some_and(|(n, v)| trim_fws(n) == "v" && trim_fws(v) == "DMARC1")
}

/// An SPF mechanism (RFC 7208 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mechanism {
    /// `+` (pass, also when none is written), `-`, `~` or `?`.
    pub(crate) qualifier: char,
    /// Its name, in lower case: all, include, a, mx, ptr, ip4, ip6 or exists.
    pub(crate) name: String,
    /// What follows its name, without the `:`: a domain, an address, and any `/` length.
    pub(crate) value: Option<String>,
}

impl Mechanism {
    /// Whether it passes what it matches.
    #[must_use]
    pub(crate) fn passes(&self) -> bool {
        self.qualifier == '+'
    }

    /// Its domain, in lower case without a final dot or `/` length, if it names one.
    #[must_use]
    pub(crate) fn domain(&self) -> Option<String> {
        let value = self.value.as_deref()?;
        let domain = value.split('/').next().unwrap_or(value);
        Some(domain.trim_end_matches('.').to_ascii_lowercase())
    }
}

/// An SPF record's terms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Spf {
    /// Its mechanisms, in order.
    pub(crate) mechanisms: Vec<Mechanism>,
    /// Its modifiers, such as `redirect`, with names in lower case.
    pub(crate) modifiers: Vec<(String, String)>,
}

const MECHANISMS: [&str; 8] = ["all", "include", "a", "mx", "ptr", "ip4", "ip6", "exists"];

/// Reads an SPF record into its mechanisms and modifiers.
///
/// # Errors
/// If it is too long, does not start with `v=spf1`, or holds a term that is neither a known
/// mechanism nor a modifier.
pub(crate) fn spf(text: &str) -> Result<Spf, RecordError> {
    if text.len() > MAX_RECORD {
        return Err(RecordError::TooLong);
    }
    if !is_spf(text) {
        return Err(RecordError::NotSpf);
    }
    let mut out = Spf::default();
    for term in text[6..].split(' ').filter(|t| !t.is_empty()) {
        if out.mechanisms.len() + out.modifiers.len() == MAX_TERMS {
            return Err(RecordError::TooLong);
        }
        let bad = || RecordError::BadTerm(term.to_owned());
        if !term.chars().all(|c| c.is_ascii_graphic()) {
            return Err(bad());
        }
        let split = term.find([':', '/', '=']);
        if let Some(at) = split
            && term[at..].starts_with('=')
        {
            let (name, value) = (&term[..at], &term[at + 1..]);
            let mut chars = name.chars();
            let name_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
                && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
            if !name_ok {
                return Err(bad());
            }
            out.modifiers
                .push((name.to_ascii_lowercase(), value.to_owned()));
            continue;
        }
        let (qualifier, rest) = match term.chars().next() {
            Some(q @ ('+' | '-' | '~' | '?')) => (q, &term[1..]),
            _ => ('+', term),
        };
        let (name, value) = match rest.find([':', '/']) {
            Some(at) if rest[at..].starts_with(':') => (&rest[..at], Some(&rest[at + 1..])),
            Some(at) => (&rest[..at], Some(&rest[at..])),
            None => (rest, None),
        };
        let name = name.to_ascii_lowercase();
        if !MECHANISMS.contains(&name.as_str()) || value.is_some_and(str::is_empty) {
            return Err(bad());
        }
        out.mechanisms.push(Mechanism {
            qualifier,
            name,
            value: value.map(str::to_owned),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn tag_lists_are_read_as_rfc_6376_writes_them() {
        assert_eq!(
            tag_list("v=DKIM1; k=rsa; p=MIIB IjAN\r\n\tBgkq;").unwrap(),
            pairs(&[("v", "DKIM1"), ("k", "rsa"), ("p", "MIIB IjAN\r\n\tBgkq")])
        );
        assert_eq!(
            tag_list(" v = DMARC1 ;p=none;; rua=mailto:d@example.com ").unwrap(),
            pairs(&[
                ("v", "DMARC1"),
                ("p", "none"),
                ("rua", "mailto:d@example.com")
            ])
        );
        assert_eq!(tag_list("").unwrap(), pairs(&[]));
        assert_eq!(tag_list("t=").unwrap(), pairs(&[("t", "")]));
        assert_eq!(tag(&tag_list("a=1;b=2").unwrap(), "b"), Some("2"));
        assert_eq!(tag(&tag_list("a=1;b=2").unwrap(), "B"), None);
    }

    #[test]
    fn malformed_tag_lists_are_refused() {
        assert_eq!(tag_list("v"), Err(RecordError::NoEquals("v".into())));
        assert_eq!(tag_list("1v=x"), Err(RecordError::BadName("1v".into())));
        assert_eq!(tag_list("=x"), Err(RecordError::BadName(String::new())));
        assert_eq!(tag_list("v-1=x"), Err(RecordError::BadName("v-1".into())));
        assert_eq!(
            tag_list("p=a\u{7f}b"),
            Err(RecordError::BadValue("p".into()))
        );
        assert_eq!(tag_list("p=é"), Err(RecordError::BadValue("p".into())));
        assert_eq!(
            tag_list("p=1; p=2"),
            Err(RecordError::Duplicate("p".into()))
        );
        assert_eq!(
            tag_list(&"a".repeat(MAX_RECORD + 1)),
            Err(RecordError::TooLong)
        );
        let many = (0..=MAX_TERMS)
            .map(|i| format!("t{i}=x"))
            .collect::<Vec<_>>()
            .join(";");
        assert_eq!(tag_list(&many), Err(RecordError::TooLong));
    }

    #[test]
    fn dmarc_and_spf_records_are_told_from_other_txt_records() {
        assert!(is_dmarc("v=DMARC1; p=none"));
        assert!(is_dmarc(" v = DMARC1"));
        assert!(!is_dmarc("p=none; v=DMARC1"));
        assert!(!is_dmarc("v=DMARC2; p=none"));
        assert!(!is_dmarc("google-site-verification=abc"));
        assert!(is_spf("v=spf1"));
        assert!(is_spf("V=SPF1 -all"));
        assert!(!is_spf("v=spf10 -all"));
        assert!(!is_spf("v=spf"));
        assert!(!is_spf("v=DKIM1"));
    }

    #[test]
    fn spf_records_are_read_into_mechanisms_and_modifiers() {
        let read = spf(
            "v=spf1 a:Mail.Example.COM. mx -a:bad.example include:mailgun.org \
                        ip4:192.0.2.0/24 a/24 ~all redirect=_spf.example.com",
        )
        .unwrap();
        let names: Vec<(char, &str, Option<&str>)> = read
            .mechanisms
            .iter()
            .map(|m| (m.qualifier, m.name.as_str(), m.value.as_deref()))
            .collect();
        assert_eq!(
            names,
            [
                ('+', "a", Some("Mail.Example.COM.")),
                ('+', "mx", None),
                ('-', "a", Some("bad.example")),
                ('+', "include", Some("mailgun.org")),
                ('+', "ip4", Some("192.0.2.0/24")),
                ('+', "a", Some("/24")),
                ('~', "all", None),
            ]
        );
        assert_eq!(
            read.mechanisms[0].domain().as_deref(),
            Some("mail.example.com")
        );
        assert!(read.mechanisms[0].passes() && !read.mechanisms[2].passes());
        assert_eq!(read.mechanisms[5].domain().as_deref(), Some(""));
        assert_eq!(
            read.modifiers,
            [("redirect".to_owned(), "_spf.example.com".to_owned())]
        );
        assert_eq!(spf("v=spf1").unwrap(), Spf::default());
    }

    #[test]
    fn malformed_spf_records_are_refused() {
        assert_eq!(spf("v=spf2 -all"), Err(RecordError::NotSpf));
        assert_eq!(spf("spf1 -all"), Err(RecordError::NotSpf));
        assert_eq!(
            spf("v=spf1 bogus"),
            Err(RecordError::BadTerm("bogus".into()))
        );
        assert_eq!(spf("v=spf1 a:"), Err(RecordError::BadTerm("a:".into())));
        assert_eq!(spf("v=spf1 1x=y"), Err(RecordError::BadTerm("1x=y".into())));
        assert_eq!(
            spf("v=spf1 a\tmx"),
            Err(RecordError::BadTerm("a\tmx".into()))
        );
        let many = format!("v=spf1{}", " mx".repeat(MAX_TERMS + 1));
        assert_eq!(spf(&many), Err(RecordError::TooLong));
    }
}
