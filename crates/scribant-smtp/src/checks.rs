//! Whether a message is what it claims to be (spec 6.8, decision 0098): SPF for `MAIL FROM` and
//! `HELO`, DKIM, ARC and DMARC, checked with `mail-auth` against DNS.
//!
//! The results are kept with the item as an `Authentication-Results` header (RFC 8601), and
//! summed up for the verdict: a DMARC failure under `p=reject` is refused, other failures go to
//! quarantine. A DNS failure proves nothing either way, so it is neither a pass nor a fail.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use mail_auth::dmarc::Policy;
use mail_auth::dmarc::verify::DmarcParameters;
use mail_auth::headers::HeaderWriter;
use mail_auth::hickory_resolver::config::{
    ConnectionConfig, NameServerConfig, ResolverConfig, ResolverOpts,
};
use mail_auth::spf::verify::SpfParameters;
use mail_auth::{
    AuthenticatedMessage, AuthenticationResults, DkimResult, DmarcResult, MessageAuthenticator,
    SpfResult,
};

use crate::command::Mailbox;

/// How long one DNS query may take.
const DNS_TIMEOUT: Duration = Duration::from_secs(5);

/// The outcome of one kind of check, as the verdict and the spam rules read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It passed.
    Pass,
    /// It failed: the sender's own records say the message is not theirs.
    Fail,
    /// SPF's `~all`: probably not theirs.
    SoftFail,
    /// Nothing to check: no record, or no signature.
    None,
    /// A record that says nothing either way (SPF `?all`, or a DKIM signature that cannot be
    /// used).
    Neutral,
    /// DNS failed, so nothing is known.
    Unknown,
}

/// What a sender's DMARC record asks to be done with mail that fails it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmarcPolicy {
    /// Nothing; or no policy at all.
    None,
    /// Treat it as suspect.
    Quarantine,
    /// Refuse it.
    Reject,
}

/// Everything known of a message's authenticity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authentication {
    /// SPF, for the `MAIL FROM` domain, or the `HELO` name for a bounce.
    pub spf: Outcome,
    /// DKIM: a pass if any signature passes.
    pub dkim: Outcome,
    /// The domains whose DKIM signatures passed.
    pub dkim_domains: Vec<String>,
    /// ARC: whether the chain of sealed forwarders holds.
    pub arc: Outcome,
    /// DMARC, for the `From` domain.
    pub dmarc: Outcome,
    /// What the `From` domain's DMARC record asks for mail that fails.
    pub dmarc_policy: DmarcPolicy,
    /// The domain of the `From` address, in lower case.
    pub from_domain: String,
    /// The results as an `Authentication-Results` header field, with its name and CRLF.
    pub header: String,
}

impl Authentication {
    /// Whether DMARC failed under a policy of rejecting, which the gateway honours by refusing.
    #[must_use]
    pub fn must_refuse(&self) -> bool {
        self.dmarc == Outcome::Fail && self.dmarc_policy == DmarcPolicy::Reject
    }

    /// Whether the message is forged as far as the checks can tell: DMARC failed, or SPF
    /// failed outright. Such mail goes to quarantine.
    #[must_use]
    pub fn is_forged(&self) -> bool {
        self.dmarc == Outcome::Fail || self.spf == Outcome::Fail
    }
}

/// Why checking could not start.
#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    /// The DNS resolver could not be made from the settings or the system's configuration.
    #[error("the DNS resolver could not be set up: {0}")]
    Resolver(String),
}

/// The checker, holding its DNS resolver.
#[derive(Clone)]
pub struct Checker {
    authenticator: MessageAuthenticator,
    hostname: String,
}

impl std::fmt::Debug for Checker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checker")
            .field("hostname", &self.hostname)
            .finish_non_exhaustive()
    }
}

impl Checker {
    /// A checker asking `nameservers`, or the system's when there are none. `hostname` is the
    /// instance's host: it names the checker in the results, and in SPF's `r` macro.
    ///
    /// # Errors
    /// If no resolver can be made.
    pub fn new(
        nameservers: &[SocketAddr],
        hostname: impl Into<String>,
    ) -> Result<Self, CheckError> {
        let mut options = ResolverOpts::default();
        options.timeout = DNS_TIMEOUT;
        options.attempts = 2;
        options.edns0 = true;
        let authenticator = if nameservers.is_empty() {
            MessageAuthenticator::new_system_conf()
        } else {
            let servers = nameservers
                .iter()
                .map(|addr| {
                    let mut udp = ConnectionConfig::udp();
                    udp.port = addr.port();
                    let mut tcp = ConnectionConfig::tcp();
                    tcp.port = addr.port();
                    NameServerConfig::new(addr.ip(), true, vec![udp, tcp])
                })
                .collect();
            MessageAuthenticator::new(ResolverConfig::from_name_servers(servers), options)
        }
        .map_err(|e| CheckError::Resolver(e.to_string()))?;
        Ok(Self {
            authenticator,
            hostname: hostname.into(),
        })
    }

    /// Checks `message`, sent from `peer` after `helo`, with the reverse path `from`. `None` if
    /// the message cannot be read as a message at all, which the gateway treats as a failed
    /// check. A message with no `From` is read, with no domain for DMARC to check; the gateway
    /// refuses to deliver it as a contact's anyway.
    pub async fn check(
        &self,
        peer: IpAddr,
        helo: &str,
        from: Option<&Mailbox>,
        message: &[u8],
    ) -> Option<Authentication> {
        let parsed = AuthenticatedMessage::parse(message)?;
        let sender = from.map(ToString::to_string).unwrap_or_default();
        let spf_parameters = SpfParameters::helo_and_mail_from(peer, helo, &self.hostname, &sender);
        let (dkim, arc, spf) = tokio::join!(
            self.authenticator.verify_dkim(&parsed),
            self.authenticator.verify_arc(&parsed),
            self.authenticator.verify_spf(spf_parameters),
        );
        let dmarc = self
            .authenticator
            .verify_dmarc(DmarcParameters::new(&parsed, &dkim, spf.domain(), &spf))
            .await;
        let header = AuthenticationResults::new(&self.hostname)
            .with_spf_result(&spf, &spf_parameters)
            .with_dkim_results(&dkim, parsed.first_from_address())
            .with_arc_result(&arc, peer)
            .with_dmarc_result(&dmarc)
            .to_header();
        let dkim_domains = dkim
            .iter()
            .filter(|d| d.result() == &DkimResult::Pass)
            .filter_map(|d| d.signature().map(|s| s.d.to_ascii_lowercase()))
            .collect();
        Some(Authentication {
            spf: spf_outcome(spf.result()),
            dkim: dkim_outcome(dkim.iter().map(mail_auth::DkimOutput::result)),
            dkim_domains,
            arc: dkim_outcome(std::iter::once(arc.result())),
            dmarc: dmarc_outcome(&dmarc.result()),
            dmarc_policy: match dmarc.policy() {
                Policy::Reject => DmarcPolicy::Reject,
                Policy::Quarantine => DmarcPolicy::Quarantine,
                Policy::None | Policy::Unspecified => DmarcPolicy::None,
            },
            from_domain: dmarc.domain().to_ascii_lowercase(),
            header,
        })
    }
}

fn spf_outcome(result: SpfResult) -> Outcome {
    match result {
        SpfResult::Pass => Outcome::Pass,
        SpfResult::Fail => Outcome::Fail,
        SpfResult::SoftFail => Outcome::SoftFail,
        SpfResult::Neutral => Outcome::Neutral,
        SpfResult::None => Outcome::None,
        // A record that cannot be read is the sender's error; it proves nothing either way.
        SpfResult::TempError | SpfResult::PermError => Outcome::Unknown,
    }
}

/// One outcome for several signatures: a pass if any passes, a failure if one fails and none
/// passes, and so on down.
fn dkim_outcome<'a>(results: impl Iterator<Item = &'a DkimResult>) -> Outcome {
    let mut best = Outcome::None;
    for result in results {
        let this = match result {
            DkimResult::Pass => return Outcome::Pass,
            // A body changed since it was signed is as much a failure as a bad signature, though
            // RFC 6376 6.1.3 calls it neutral: nothing else but tampering, or a forwarder that
            // rewrote it, makes it so.
            DkimResult::Fail(_)
            | DkimResult::Neutral(mail_auth::Error::Dkim(
                mail_auth::dkim::DkimError::BodyHashMismatch,
            )) => Outcome::Fail,
            DkimResult::Neutral(_) | DkimResult::PermError(_) => Outcome::Neutral,
            DkimResult::TempError(_) => Outcome::Unknown,
            DkimResult::None => Outcome::None,
        };
        best = match (best, this) {
            (Outcome::Fail, _) | (_, Outcome::Fail) => Outcome::Fail,
            (Outcome::Unknown, _) | (_, Outcome::Unknown) => Outcome::Unknown,
            (Outcome::Neutral, _) | (_, Outcome::Neutral) => Outcome::Neutral,
            _ => Outcome::None,
        };
    }
    best
}

fn dmarc_outcome(result: &DmarcResult) -> Outcome {
    match result {
        DmarcResult::Pass => Outcome::Pass,
        DmarcResult::Fail(_) => Outcome::Fail,
        DmarcResult::TempError(_) | DmarcResult::PermError(_) => Outcome::Unknown,
        DmarcResult::None => Outcome::None,
    }
}

#[cfg(test)]
pub(crate) mod tests;
