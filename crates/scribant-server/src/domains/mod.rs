//! An org's mail domains (spec 6.8): the DKIM key each is made with, the DNS records it needs
//! for mail to reach the instance and for mail from it to be trusted, and checking that they
//! are published.
//!
//! The records, for a domain on an org reached at `host`:
//!
//! - MX: the domain's mail goes to the org's host.
//! - SPF: the host may send the domain's mail, and so may any service named in
//!   `[mail] spf_include`.
//! - DKIM: the public half of the domain's key, at `<selector>._domainkey.<domain>`.
//! - DMARC: receivers quarantine mail from the domain that fails both.
//!
//! A check asks DNS for each and compares what it finds. SPF and DMARC need not be ours word
//! for word: an org may also send its domain's mail from elsewhere, or reject rather than
//! quarantine. A record that passes but could be better passes with a warning.

pub(crate) mod tags;

use std::net::SocketAddr;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use hickory_resolver::TokioResolver;
use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ResolverConfig};
use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::proto::rr::{RData, RecordType};
use rsa::pkcs8::{EncodePrivateKey as _, EncodePublicKey as _};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use zeroize::Zeroizing;

/// What a DKIM key is sealed for under the org key, bound to its domain's id.
pub(crate) const DKIM_PURPOSE: &str = "dkim";

/// The size of a domain's DKIM key: RSA of 2048 bits, which every receiver accepts and DNS
/// holds in one TXT record (RFC 8301).
pub(crate) const DKIM_BITS: usize = 2048;

/// The longest a check waits for each answer.
const TIMEOUT: Duration = Duration::from_secs(5);

/// What can go wrong with a domain's key or its check.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DomainError {
    /// The key could not be made or encoded.
    #[error("making a DKIM key: {0}")]
    Key(String),
    /// DNS could not be asked at all.
    #[error("DNS: {0}")]
    Resolver(String),
}

/// A domain's new DKIM key: the private key to seal, cleared when dropped, and the public key
/// to publish and keep.
pub(crate) struct DkimPair {
    /// The private key, as PKCS #8 DER.
    pub(crate) private: Zeroizing<Vec<u8>>,
    /// The public key, as a DER `SubjectPublicKeyInfo`.
    pub(crate) public: Vec<u8>,
}

/// Makes a DKIM key. It takes a while, so the caller runs it off the connection's thread.
///
/// # Errors
/// If there is no randomness, or the key cannot be encoded.
pub(crate) fn make_dkim_key() -> Result<DkimPair, DomainError> {
    let key = rsa::PrivateKey::new(&mut getrandom::SysRng, DKIM_BITS)
        .map_err(|e| DomainError::Key(e.to_string()))?;
    let private = key
        .to_pkcs8_der()
        .map_err(|e| DomainError::Key(e.to_string()))?;
    let public = key
        .to_public_key()
        .to_public_key_der()
        .map_err(|e| DomainError::Key(e.to_string()))?;
    Ok(DkimPair {
        private: Zeroizing::new(private.as_bytes().to_vec()),
        public: public.as_bytes().to_vec(),
    })
}

/// The selector of a key made at `at`: `scribant-YYYYMM`, so that a key made later, to rotate
/// it, is published beside the old one.
pub(crate) fn selector(at: OffsetDateTime) -> String {
    format!("scribant-{:04}{:02}", at.year(), u8::from(at.month()))
}

/// One of the four records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Mx,
    Spf,
    Dkim,
    Dmarc,
}

impl Kind {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Mx => "mx",
            Self::Spf => "spf",
            Self::Dkim => "dkim",
            Self::Dmarc => "dmarc",
        }
    }
}

/// A record a domain needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) kind: Kind,
    /// The name it is published at, without a final dot.
    pub(crate) name: String,
    /// `MX` or `TXT`.
    pub(crate) record_type: &'static str,
    /// What to publish.
    pub(crate) value: String,
}

/// What publishes a domain's records: the org's host, the domain's DKIM key, and the
/// instance's mail settings.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Domain<'a> {
    /// The org's main address, which mail to the domain reaches and comes from.
    pub(crate) host: &'a str,
    /// Every host name the server answers at for the org: a record that names an old address
    /// is right for as long as it answers (decision 0199).
    pub(crate) hosts: &'a [String],
    /// The domain.
    pub(crate) name: &'a str,
    /// Its DKIM key's selector.
    pub(crate) selector: &'a str,
    /// Its DKIM public key, as a DER `SubjectPublicKeyInfo`.
    pub(crate) public_key: &'a [u8],
}

impl Domain<'_> {
    /// Whether `name` is one of the org's own host names.
    fn is_ours(&self, name: &str) -> bool {
        let name = bare(name);
        name == bare(self.host) || self.hosts.iter().any(|h| bare(h) == name)
    }
}

/// The instance's mail settings for domains (spec 6.8).
#[derive(Debug, Clone, Default)]
pub(crate) struct MailDns {
    /// Other senders an SPF record may name with `include:`, such as a relay.
    pub(crate) spf_include: Vec<String>,
    /// The DNS servers to ask; the system's when empty.
    pub(crate) nameservers: Vec<SocketAddr>,
}

impl MailDns {
    /// The records `domain` needs.
    pub(crate) fn wanted(&self, domain: &Domain<'_>) -> Vec<Wanted> {
        let mut spf = vec!["v=spf1".to_owned(), format!("a:{}", domain.host)];
        spf.extend(self.spf_include.iter().map(|i| format!("include:{i}")));
        spf.push("~all".to_owned());
        vec![
            Wanted {
                kind: Kind::Mx,
                name: domain.name.to_owned(),
                record_type: "MX",
                value: format!("10 {}.", domain.host),
            },
            Wanted {
                kind: Kind::Spf,
                name: domain.name.to_owned(),
                record_type: "TXT",
                value: spf.join(" "),
            },
            Wanted {
                kind: Kind::Dkim,
                name: format!("{}._domainkey.{}", domain.selector, domain.name),
                record_type: "TXT",
                value: format!("v=DKIM1; k=rsa; p={}", BASE64.encode(domain.public_key)),
            },
            Wanted {
                kind: Kind::Dmarc,
                name: format!("_dmarc.{}", domain.name),
                record_type: "TXT",
                value: "v=DMARC1; p=quarantine; adkim=r; aspf=r".to_owned(),
            },
        ]
    }

    fn resolver(&self) -> Result<TokioResolver, DomainError> {
        let resolver_error =
            |e: hickory_resolver::net::NetError| DomainError::Resolver(e.to_string());
        let mut builder = if self.nameservers.is_empty() {
            TokioResolver::builder_tokio().map_err(resolver_error)?
        } else {
            let servers = self
                .nameservers
                .iter()
                .map(|addr| {
                    let mut udp = ConnectionConfig::udp();
                    udp.port = addr.port();
                    let mut tcp = ConnectionConfig::tcp();
                    tcp.port = addr.port();
                    NameServerConfig::new(addr.ip(), true, vec![udp, tcp])
                })
                .collect();
            TokioResolver::builder_with_config(
                ResolverConfig::from_name_servers(servers),
                TokioRuntimeProvider::default(),
            )
        };
        let options = builder.options_mut();
        // Each check asks afresh: a record just published must be seen.
        options.cache_size = 0;
        options.timeout = TIMEOUT;
        options.attempts = 2;
        options.edns0 = true;
        builder.build().map_err(resolver_error)
    }

    /// Asks DNS for `domain`'s records and judges each.
    ///
    /// # Errors
    /// If DNS cannot be asked at all. A record that cannot be looked up is judged
    /// [`Status::Failed`] instead.
    pub(crate) async fn check(&self, domain: &Domain<'_>) -> Result<Vec<Found>, DomainError> {
        let resolver = self.resolver()?;
        let dkim_name = format!("{}._domainkey.{}", domain.selector, domain.name);
        let dmarc_name = format!("_dmarc.{}", domain.name);
        let (mx, txt, dkim, dmarc) = futures::join!(
            mx_records(&resolver, domain.name),
            txt_records(&resolver, domain.name),
            txt_records(&resolver, &dkim_name),
            txt_records(&resolver, &dmarc_name),
        );
        let mx = judge_mx(domain, &mx);
        let mx_ok = mx.status == Status::Ok;
        Ok(vec![
            mx,
            judge_spf(domain, &self.spf_include, mx_ok, &txt),
            judge_dkim(domain.public_key, &dkim),
            judge_dmarc(&dmarc),
        ])
    }
}

/// What DNS answered for one name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer<T> {
    /// These records.
    Records(Vec<T>),
    /// No records of the type asked for, or no such name.
    None,
    /// No answer: a timeout or a server failure.
    Failed(String),
}

fn fqdn(name: &str) -> String {
    format!("{name}.")
}

fn answer_error<T>(error: &hickory_resolver::net::NetError) -> Answer<T> {
    if error.is_no_records_found() || error.is_nx_domain() {
        Answer::None
    } else {
        Answer::Failed(error.to_string())
    }
}

async fn mx_records(resolver: &TokioResolver, name: &str) -> Answer<(u16, String)> {
    match resolver.lookup(fqdn(name), RecordType::MX).await {
        Ok(lookup) => Answer::Records(
            lookup
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    RData::MX(mx) => Some((mx.preference, mx.exchange.to_ascii())),
                    _ => None,
                })
                .collect(),
        ),
        Err(error) => answer_error(&error),
    }
}

async fn txt_records(resolver: &TokioResolver, name: &str) -> Answer<String> {
    match resolver.lookup(fqdn(name), RecordType::TXT).await {
        Ok(lookup) => Answer::Records(
            lookup
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    // A record of several strings is read as one, joined without spaces
                    // (RFC 7208 3.3, RFC 6376 3.6.2.2).
                    RData::TXT(txt) => Some(
                        txt.txt_data
                            .iter()
                            .map(|s| String::from_utf8_lossy(s))
                            .collect::<String>(),
                    ),
                    _ => None,
                })
                .collect(),
        ),
        Err(error) => answer_error(&error),
    }
}

/// How a record fared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Status {
    /// Right.
    Ok,
    /// Good enough to work, but could be better.
    Warning,
    /// Not published.
    Missing,
    /// Published, but not right.
    Wrong,
    /// DNS did not answer.
    Failed,
}

impl Status {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warning => "warning",
            Self::Missing => "missing",
            Self::Wrong => "wrong",
            Self::Failed => "failed",
        }
    }

    /// Whether the record works.
    pub(crate) const fn passes(self) -> bool {
        matches!(self, Self::Ok | Self::Warning)
    }
}

/// What a check found for one record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Found {
    pub(crate) kind: Kind,
    pub(crate) status: Status,
    /// The records DNS gave, as text.
    pub(crate) records: Vec<String>,
    /// Why, when it is not simply right.
    pub(crate) note: String,
}

impl Found {
    fn new(kind: Kind, status: Status, records: Vec<String>, note: impl Into<String>) -> Self {
        Self {
            kind,
            status,
            records,
            note: note.into(),
        }
    }
}

/// Whether every record works.
pub(crate) fn verified(found: &[Found]) -> bool {
    !found.is_empty() && found.iter().all(|f| f.status.passes())
}

/// The domain name in a DNS name: lower case, without a final dot.
fn bare(name: &str) -> String {
    name.trim_end_matches('.').to_ascii_lowercase()
}

/// MX: one of the domain's mail exchangers is the org's host, by any of its names.
pub(crate) fn judge_mx(domain: &Domain<'_>, answer: &Answer<(u16, String)>) -> Found {
    let records = match answer {
        Answer::Records(r) if !r.is_empty() => r,
        Answer::Records(_) | Answer::None => {
            return Found::new(Kind::Mx, Status::Missing, Vec::new(), "no MX record");
        }
        Answer::Failed(why) => return Found::new(Kind::Mx, Status::Failed, Vec::new(), why),
    };
    let found: Vec<String> = records.iter().map(|(p, e)| format!("{p} {e}")).collect();
    let host = bare(domain.host);
    let ours: Vec<u16> = records
        .iter()
        .filter(|(_, e)| domain.is_ours(e))
        .map(|(p, _)| *p)
        .collect();
    let Some(&best_ours) = ours.iter().min() else {
        return Found::new(
            Kind::Mx,
            Status::Wrong,
            found,
            format!("no MX record names {host}"),
        );
    };
    if records
        .iter()
        .any(|(p, e)| *p < best_ours && !domain.is_ours(e))
    {
        return Found::new(
            Kind::Mx,
            Status::Warning,
            found,
            format!("another exchanger is preferred to {host}, so mail reaches it first"),
        );
    }
    Found::new(Kind::Mx, Status::Ok, found, "")
}

/// SPF: exactly one SPF record, which lets the org's host send: by `a:<host>`, by `mx` when the
/// MX record is ours, or by including a sender the instance names.
pub(crate) fn judge_spf(
    domain: &Domain<'_>,
    includes: &[String],
    mx_ok: bool,
    answer: &Answer<String>,
) -> Found {
    let records: Vec<String> = match answer {
        Answer::Records(r) => r.iter().filter(|t| tags::is_spf(t)).cloned().collect(),
        Answer::None => Vec::new(),
        Answer::Failed(why) => return Found::new(Kind::Spf, Status::Failed, Vec::new(), why),
    };
    let record = match records.as_slice() {
        [] => return Found::new(Kind::Spf, Status::Missing, Vec::new(), "no SPF record"),
        [one] => one.clone(),
        _ => {
            return Found::new(
                Kind::Spf,
                Status::Wrong,
                records,
                "more than one SPF record; receivers treat that as an error",
            );
        }
    };
    let spf = match tags::spf(&record) {
        Ok(spf) => spf,
        Err(error) => {
            return Found::new(Kind::Spf, Status::Wrong, vec![record], error.to_string());
        }
    };
    let host = bare(domain.host);
    let name = bare(domain.name);
    let lets_us_send = |m: &tags::Mechanism| match m.name.as_str() {
        "a" => m.domain().is_some_and(|d| domain.is_ours(&d)),
        "mx" => mx_ok && m.domain().is_none_or(|d| d.is_empty() || d == name),
        "include" => m
            .domain()
            .is_some_and(|d| includes.iter().any(|i| bare(i) == d)),
        _ => false,
    };
    // Anything after `all` is never reached.
    let reached = spf
        .mechanisms
        .iter()
        .take_while(|m| m.name != "all")
        .filter(|m| m.passes())
        .any(lets_us_send);
    if !reached {
        return Found::new(
            Kind::Spf,
            Status::Wrong,
            vec![record],
            format!("it does not let {host} send; add a:{host} before its `all`"),
        );
    }
    if spf
        .mechanisms
        .iter()
        .any(|m| m.name == "all" && m.qualifier == '+')
    {
        return Found::new(
            Kind::Spf,
            Status::Warning,
            vec![record],
            "+all lets anyone send as the domain; end it with ~all or -all",
        );
    }
    Found::new(Kind::Spf, Status::Ok, vec![record], "")
}

/// DKIM: a key record whose `p=` is the domain's public key.
pub(crate) fn judge_dkim(public_key: &[u8], answer: &Answer<String>) -> Found {
    let records = match answer {
        Answer::Records(r) if !r.is_empty() => r.clone(),
        Answer::Records(_) | Answer::None => {
            return Found::new(Kind::Dkim, Status::Missing, Vec::new(), "no DKIM record");
        }
        Answer::Failed(why) => return Found::new(Kind::Dkim, Status::Failed, Vec::new(), why),
    };
    let mut note = String::from("the published key is not this domain's");
    for record in &records {
        let list = match tags::tag_list(record) {
            Ok(list) => list,
            Err(error) => {
                note = error.to_string();
                continue;
            }
        };
        if tags::tag(&list, "v").is_some_and(|v| v != "DKIM1") {
            note = "its version is not DKIM1".into();
            continue;
        }
        if tags::tag(&list, "k").is_some_and(|k| k != "rsa") {
            note = "its key type is not rsa".into();
            continue;
        }
        let Some(p) = tags::tag(&list, "p") else {
            note = "it has no p= key".into();
            continue;
        };
        let p: String = p.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        if p.is_empty() {
            note = "its key is revoked (p= is empty)".into();
            continue;
        }
        if BASE64.decode(p.as_bytes()).is_ok_and(|k| k == public_key) {
            return Found::new(Kind::Dkim, Status::Ok, records, "");
        }
    }
    Found::new(Kind::Dkim, Status::Wrong, records, note)
}

/// DMARC: one DMARC record, with a policy.
pub(crate) fn judge_dmarc(answer: &Answer<String>) -> Found {
    let records: Vec<String> = match answer {
        Answer::Records(r) => r.iter().filter(|t| tags::is_dmarc(t)).cloned().collect(),
        Answer::None => Vec::new(),
        Answer::Failed(why) => return Found::new(Kind::Dmarc, Status::Failed, Vec::new(), why),
    };
    let record = match records.as_slice() {
        [] => return Found::new(Kind::Dmarc, Status::Missing, Vec::new(), "no DMARC record"),
        [one] => one.clone(),
        _ => {
            return Found::new(
                Kind::Dmarc,
                Status::Wrong,
                records,
                "more than one DMARC record; receivers then apply none",
            );
        }
    };
    let list = match tags::tag_list(&record) {
        Ok(list) => list,
        Err(error) => {
            return Found::new(Kind::Dmarc, Status::Wrong, vec![record], error.to_string());
        }
    };
    match tags::tag(&list, "p") {
        Some("quarantine" | "reject") => Found::new(Kind::Dmarc, Status::Ok, vec![record], ""),
        Some("none") => Found::new(
            Kind::Dmarc,
            Status::Warning,
            vec![record],
            "p=none asks receivers to deliver mail that fails; p=quarantine protects the domain",
        ),
        Some(other) => Found::new(
            Kind::Dmarc,
            Status::Wrong,
            vec![record],
            format!("p={other} is not a policy: none, quarantine or reject"),
        ),
        None => Found::new(
            Kind::Dmarc,
            Status::Wrong,
            vec![record],
            "it has no p= policy",
        ),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const HOST: &str = "acme.scribant.example";

    fn domain(public_key: &[u8]) -> Domain<'_> {
        Domain {
            host: HOST,
            hosts: &[],
            name: "acme.com",
            selector: "scribant-202612",
            public_key,
        }
    }

    fn txt(records: &[&str]) -> Answer<String> {
        Answer::Records(records.iter().map(|r| (*r).to_owned()).collect())
    }

    #[test]
    fn the_wanted_records_name_the_host_key_and_policy() {
        let dns = MailDns {
            spf_include: vec!["mailgun.org".into()],
            nameservers: Vec::new(),
        };
        let wanted = dns.wanted(&domain(&[1, 2, 3]));
        let rows: Vec<(Kind, &str, &str, &str)> = wanted
            .iter()
            .map(|w| (w.kind, w.name.as_str(), w.record_type, w.value.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                (Kind::Mx, "acme.com", "MX", "10 acme.scribant.example."),
                (
                    Kind::Spf,
                    "acme.com",
                    "TXT",
                    "v=spf1 a:acme.scribant.example include:mailgun.org ~all"
                ),
                (
                    Kind::Dkim,
                    "scribant-202612._domainkey.acme.com",
                    "TXT",
                    "v=DKIM1; k=rsa; p=AQID"
                ),
                (
                    Kind::Dmarc,
                    "_dmarc.acme.com",
                    "TXT",
                    "v=DMARC1; p=quarantine; adkim=r; aspf=r"
                ),
            ]
        );
        // What is published passes.
        let d = domain(&[1, 2, 3]);
        assert_eq!(
            judge_spf(&d, &dns.spf_include, false, &txt(&[&wanted[1].value])).status,
            Status::Ok
        );
        assert_eq!(
            judge_dkim(&[1, 2, 3], &txt(&[&wanted[2].value])).status,
            Status::Ok
        );
        assert_eq!(judge_dmarc(&txt(&[&wanted[3].value])).status, Status::Ok);
    }

    #[test]
    fn selectors_name_the_month_a_key_was_made() {
        let at = time::macros::datetime!(2026-03-09 12:00 UTC);
        assert_eq!(selector(at), "scribant-202603");
        assert!(tags::tag_list(&format!("s={}", selector(at))).is_ok());
    }

    #[test]
    fn mx_must_name_the_host() {
        let d = domain(&[1]);
        let mx = |r: &[(u16, &str)]| {
            Answer::Records(r.iter().map(|(p, e)| (*p, (*e).to_owned())).collect())
        };
        let ok = judge_mx(&d, &mx(&[(10, "ACME.scribant.example.")]));
        assert_eq!(
            (ok.status, ok.records),
            (Status::Ok, vec!["10 ACME.scribant.example.".into()])
        );
        assert_eq!(
            judge_mx(
                &d,
                &mx(&[(10, "acme.scribant.example."), (20, "backup.example.")])
            )
            .status,
            Status::Ok
        );
        assert_eq!(
            judge_mx(
                &d,
                &mx(&[(5, "other.example."), (10, "acme.scribant.example.")])
            )
            .status,
            Status::Warning
        );
        assert_eq!(
            judge_mx(&d, &mx(&[(10, "other.example.")])).status,
            Status::Wrong
        );
        assert_eq!(judge_mx(&d, &mx(&[])).status, Status::Missing);
        assert_eq!(judge_mx(&d, &Answer::None).status, Status::Missing);
        assert_eq!(
            judge_mx(&d, &Answer::Failed("timeout".into())).status,
            Status::Failed
        );
    }

    #[test]
    fn records_that_name_an_address_left_behind_are_right_while_it_answers() {
        let hosts = [HOST.to_owned(), "old.example".to_owned()];
        let d = Domain {
            hosts: &hosts,
            ..domain(&[1])
        };
        let mx = |e: &str| judge_mx(&d, &Answer::Records(vec![(10, e.to_owned())])).status;
        assert_eq!(mx("old.example."), Status::Ok);
        assert_eq!(mx("other.example."), Status::Wrong);
        let spf = |r: &str| judge_spf(&d, &[], false, &txt(&[r])).status;
        assert_eq!(spf("v=spf1 a:old.example ~all"), Status::Ok);
        assert_eq!(spf("v=spf1 a:other.example ~all"), Status::Wrong);
    }

    #[test]
    fn spf_must_let_the_host_send_in_exactly_one_record() {
        let d = domain(&[1]);
        let includes = vec!["mailgun.org".to_owned()];
        let judge =
            |records: &[&str], mx_ok: bool| judge_spf(&d, &includes, mx_ok, &txt(records)).status;
        assert_eq!(
            judge(&["v=spf1 a:acme.scribant.example -all"], false),
            Status::Ok
        );
        assert_eq!(
            judge(
                &[
                    "v=spf1 include:_spf.google.com a:ACME.scribant.example. ~all",
                    "other=1"
                ],
                false
            ),
            Status::Ok
        );
        assert_eq!(
            judge(&["v=spf1 include:mailgun.org ~all"], false),
            Status::Ok
        );
        assert_eq!(judge(&["v=spf1 mx ~all"], true), Status::Ok);
        assert_eq!(judge(&["v=spf1 mx:acme.com ~all"], true), Status::Ok);
        assert_eq!(judge(&["v=spf1 mx ~all"], false), Status::Wrong);
        assert_eq!(
            judge(&["v=spf1 include:_spf.google.com ~all"], false),
            Status::Wrong
        );
        assert_eq!(
            judge(&["v=spf1 -a:acme.scribant.example ~all"], false),
            Status::Wrong
        );
        assert_eq!(
            judge(&["v=spf1 -all a:acme.scribant.example"], false),
            Status::Wrong
        );
        assert_eq!(
            judge(&["v=spf1 a:acme.scribant.example +all"], false),
            Status::Warning
        );
        assert_eq!(
            judge(
                &["v=spf1 a:acme.scribant.example ~all", "v=spf1 -all"],
                false
            ),
            Status::Wrong
        );
        assert_eq!(judge(&["v=spf1 nonsense"], false), Status::Wrong);
        assert_eq!(
            judge(&["google-site-verification=x"], false),
            Status::Missing
        );
        assert_eq!(judge(&[], false), Status::Missing);
        assert_eq!(
            judge_spf(&d, &includes, true, &Answer::Failed("x".into())).status,
            Status::Failed
        );
    }

    #[test]
    fn dkim_must_publish_the_domains_key() {
        let key = [9u8, 8, 7, 6, 5];
        let p = BASE64.encode(key);
        let judge = |records: &[&str]| judge_dkim(&key, &txt(records)).status;
        assert_eq!(judge(&[&format!("v=DKIM1; k=rsa; p={p}")]), Status::Ok);
        // Spaces inside the key, as long records are often written, and no v= or k=.
        let (a, b) = p.split_at(3);
        assert_eq!(judge(&[&format!("p={a} {b}")]), Status::Ok);
        assert_eq!(judge(&["v=DKIM1; p=AAAA"]), Status::Wrong);
        assert_eq!(
            judge(&[&format!("v=DKIM1; k=ed25519; p={p}")]),
            Status::Wrong
        );
        assert_eq!(judge(&[&format!("v=DKIM2; p={p}")]), Status::Wrong);
        assert_eq!(judge(&["v=DKIM1; p="]), Status::Wrong);
        assert_eq!(judge(&["v=DKIM1; k=rsa"]), Status::Wrong);
        assert_eq!(judge(&["garbage"]), Status::Wrong);
        assert_eq!(judge(&["junk", &format!("p={p}")]), Status::Ok);
        assert_eq!(judge(&[]), Status::Missing);
        assert_eq!(judge_dkim(&key, &Answer::None).status, Status::Missing);
    }

    #[test]
    fn dmarc_needs_one_record_with_a_policy() {
        let judge = |records: &[&str]| judge_dmarc(&txt(records)).status;
        assert_eq!(
            judge(&["v=DMARC1; p=quarantine; adkim=r; aspf=r"]),
            Status::Ok
        );
        assert_eq!(
            judge(&["v=DMARC1; p=reject; rua=mailto:x@acme.com"]),
            Status::Ok
        );
        assert_eq!(judge(&["v=DMARC1; p=none"]), Status::Warning);
        assert_eq!(judge(&["v=DMARC1; p=maybe"]), Status::Wrong);
        assert_eq!(judge(&["v=DMARC1; rua=mailto:x@acme.com"]), Status::Wrong);
        assert_eq!(
            judge(&["v=DMARC1; p=none", "v=DMARC1; p=reject"]),
            Status::Wrong
        );
        assert_eq!(judge(&["v=DMARC1; p=reject; p=none"]), Status::Wrong);
        assert_eq!(judge(&["something else"]), Status::Missing);
        assert_eq!(judge(&[]), Status::Missing);
    }

    #[test]
    fn a_domain_is_verified_when_every_record_works() {
        let f = |status| Found::new(Kind::Mx, status, Vec::new(), "");
        assert!(verified(&[f(Status::Ok), f(Status::Warning)]));
        assert!(!verified(&[f(Status::Ok), f(Status::Missing)]));
        assert!(!verified(&[f(Status::Failed)]));
        assert!(!verified(&[]));
    }

    #[test]
    fn a_dkim_key_signs_what_its_public_half_checks() {
        use rsa::pkcs8::{DecodePrivateKey as _, DecodePublicKey as _};
        use rsa::signature::{Signer as _, Verifier as _};
        let pair = make_dkim_key().unwrap();
        let private = rsa::PrivateKey::from_pkcs8_der(&pair.private).unwrap();
        let public = rsa::PublicKey::from_public_key_der(&pair.public).unwrap();
        assert_eq!(rsa::traits::PublicKeyParts::size(&public), DKIM_BITS / 8);
        let signer = rsa::pkcs1v15::SigningKey::<rsa::sha2::Sha256>::new(private);
        let signature = signer.sign(b"a message");
        let verifier = rsa::pkcs1v15::VerifyingKey::<rsa::sha2::Sha256>::new(public);
        assert!(verifier.verify(b"a message", &signature).is_ok());
        assert!(verifier.verify(b"another", &signature).is_err());
    }
}
