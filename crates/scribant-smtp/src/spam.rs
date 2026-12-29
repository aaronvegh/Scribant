//! Spam scoring (spec 6.8, decision 0098): rules, each with a name and a score, added up. A
//! message scoring [`THRESHOLD`] or more goes to quarantine. Scores are in tenths, so that they
//! add exactly.
//!
//! The rules look at what the checks found and at the message itself. None alone reaches the
//! threshold except an executable attachment: each is a sign, and spam shows several.

use std::net::IpAddr;

use crate::checks::{Authentication, Outcome};
use crate::message::Incoming;

/// The score, in tenths, at which a message goes to quarantine: 5.0.
pub const THRESHOLD: u32 = 50;

/// How far ahead of now a `Date` may be before it is suspect: a day, for clocks that are wrong.
const FUTURE_SLACK: i64 = 24 * 60 * 60;

/// How far behind now a `Date` may be before it is suspect: 30 days, for mail held up.
const PAST_SLACK: i64 = 30 * 24 * 60 * 60;

/// Attachment types that run when opened.
const EXECUTABLE: &[&str] = &[
    "app", "bat", "cmd", "com", "cpl", "exe", "hta", "jar", "js", "jse", "lnk", "msi", "pif",
    "ps1", "scr", "vbe", "vbs", "wsf",
];

/// A rule that matched, and what it scored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Matched {
    /// The rule's name, as it is kept on the item.
    pub rule: &'static str,
    /// Its score, in tenths.
    pub score: u32,
}

/// A message's score.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Score {
    /// The rules that matched, in the order they are checked.
    pub matched: Vec<Matched>,
}

impl Score {
    /// The total, in tenths.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.matched.iter().map(|m| m.score).sum()
    }

    /// Whether the message is spam.
    #[must_use]
    pub fn is_spam(&self) -> bool {
        self.total() >= THRESHOLD
    }

    /// The score as it is kept on the item: the total and each rule, such as
    /// `score=6.5 SPF_SOFTFAIL=1.5 HTML_ONLY=1.0`.
    #[must_use]
    pub fn summary(&self) -> String {
        let tenths = |t: u32| format!("{}.{}", t / 10, t % 10);
        let mut out = format!("score={}", tenths(self.total()));
        for m in &self.matched {
            out.extend([" ", m.rule, "=", &tenths(m.score)]);
        }
        out
    }

    fn add(&mut self, rule: &'static str, score: u32) {
        self.matched.push(Matched { rule, score });
    }
}

/// Scores `message`, given what the checks found and the time now, in seconds since 1970.
#[must_use]
pub fn score(message: &Incoming, checks: &Authentication, now: i64) -> Score {
    let mut score = Score::default();

    if checks.dmarc == Outcome::Fail {
        score.add("DMARC_FAIL", 40);
    }
    match checks.spf {
        Outcome::Fail => score.add("SPF_FAIL", 30),
        Outcome::SoftFail => score.add("SPF_SOFTFAIL", 15),
        _ => {}
    }
    if checks.dkim == Outcome::Fail {
        score.add("DKIM_FAIL", 20);
    }
    if checks.dkim != Outcome::Pass && checks.spf != Outcome::Pass {
        score.add("NOT_AUTHENTICATED", 15);
    }
    if checks.arc == Outcome::Fail {
        score.add("ARC_FAIL", 10);
    }

    if message.message_id.is_none() {
        score.add("NO_MESSAGE_ID", 10);
    }
    match message.date {
        None => score.add("NO_DATE", 10),
        Some(date) if date > now + FUTURE_SLACK => score.add("DATE_IN_FUTURE", 20),
        Some(date) if date < now - PAST_SLACK => score.add("DATE_LONG_AGO", 10),
        Some(_) => {}
    }
    if message.html.is_some() && !message.has_text_part {
        score.add("HTML_ONLY", 10);
    }
    let links = message.html.iter().flat_map(|h| h.links.iter());
    if links.into_iter().any(|link| links_to_ip(link)) {
        score.add("LINK_TO_IP", 25);
    }
    if message.attachments.iter().any(|a| is_executable(&a.name)) {
        score.add("EXECUTABLE_ATTACHMENT", 50);
    }
    if message.from_count > 1 {
        score.add("SEVERAL_FROM", 10);
    }
    if let Some(from) = &message.from
        && let Some(name) = &from.name
        && names_another_domain(name, &checks.from_domain)
    {
        score.add("FROM_NAME_IS_ANOTHER_ADDRESS", 25);
    }
    if message.subject.is_empty() {
        score.add("NO_SUBJECT", 5);
    }
    score
}

/// Whether `link` goes to a bare IP address, as phishing often does.
fn links_to_ip(link: &str) -> bool {
    let Some(rest) = link
        .split_once("://")
        .filter(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        })
        .map(|(_, rest)| rest)
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    if let Some(v6) = host.strip_prefix('[') {
        return v6
            .split(']')
            .next()
            .is_some_and(|h| h.parse::<IpAddr>().is_ok());
    }
    let host = host.split(':').next().unwrap_or_default();
    host.parse::<IpAddr>().is_ok()
}

fn is_executable(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| EXECUTABLE.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// Whether a display name holds an address on a domain other than the sender's, as in
/// `"ceo@bank.example" <x@elsewhere.example>`.
fn names_another_domain(name: &str, from_domain: &str) -> bool {
    name.split(|c: char| c.is_whitespace() || "<>\"'(),;".contains(c))
        .filter_map(|word| word.split_once('@'))
        .any(|(local, domain)| {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            !local.is_empty() && domain.contains('.') && domain != from_domain
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::DmarcPolicy;
    use crate::message::{Attachment, Named};
    use crate::sanitise::Sanitised;

    const NOW: i64 = 1_795_168_800;

    fn genuine() -> Authentication {
        Authentication {
            spf: Outcome::Pass,
            dkim: Outcome::Pass,
            dkim_domains: vec!["outside.example".into()],
            arc: Outcome::None,
            dmarc: Outcome::Pass,
            dmarc_policy: DmarcPolicy::Reject,
            from_domain: "outside.example".into(),
            header: String::new(),
        }
    }

    fn ordinary() -> Incoming {
        Incoming {
            from: Some(Named {
                name: Some("Grace".into()),
                address: "grace@outside.example".into(),
            }),
            from_count: 1,
            to: vec![],
            cc: vec![],
            reply_to: vec![],
            subject: "Order".into(),
            date: Some(NOW - 60),
            message_id: Some("1@outside.example".into()),
            answers: vec![],
            text: "Hello".into(),
            has_text_part: true,
            html: None,
            attachments: vec![],
            attachment_count: 0,
            automatic: false,
        }
    }

    #[test]
    fn ordinary_genuine_mail_scores_nothing() {
        let score = score(&ordinary(), &genuine(), NOW);
        assert_eq!(score.total(), 0);
        assert_eq!(score.summary(), "score=0.0");
    }

    #[test]
    fn unauthenticated_mail_alone_is_not_spam() {
        let checks = Authentication {
            spf: Outcome::None,
            dkim: Outcome::None,
            dmarc: Outcome::None,
            ..genuine()
        };
        let score = score(&ordinary(), &checks, NOW);
        assert_eq!(score.summary(), "score=1.5 NOT_AUTHENTICATED=1.5");
        assert!(!score.is_spam());
    }

    #[test]
    fn several_signs_together_are_spam() {
        let checks = Authentication {
            spf: Outcome::SoftFail,
            dkim: Outcome::None,
            dmarc: Outcome::None,
            ..genuine()
        };
        let mut message = ordinary();
        message.message_id = None;
        message.has_text_part = false;
        message.html = Some(Sanitised {
            html: String::new(),
            remote_images: vec![],
            links: vec!["http://203.0.113.5/login".into()],
        });
        let score = score(&message, &checks, NOW);
        assert_eq!(
            score.summary(),
            "score=7.5 SPF_SOFTFAIL=1.5 NOT_AUTHENTICATED=1.5 NO_MESSAGE_ID=1.0 HTML_ONLY=1.0 LINK_TO_IP=2.5"
        );
        assert!(score.is_spam());
    }

    #[test]
    fn an_executable_attachment_alone_is_spam() {
        let mut message = ordinary();
        message.attachments.push(Attachment {
            name: "invoice.PDF.exe".into(),
            content_type: "application/octet-stream".into(),
            content: vec![],
            content_id: None,
        });
        assert!(score(&message, &genuine(), NOW).is_spam());
    }

    #[test]
    fn dates_far_from_now_are_suspect() {
        let mut message = ordinary();
        message.date = Some(NOW + 3 * 24 * 3600);
        assert_eq!(
            score(&message, &genuine(), NOW).summary(),
            "score=2.0 DATE_IN_FUTURE=2.0"
        );
        message.date = Some(NOW - 90 * 24 * 3600);
        assert_eq!(
            score(&message, &genuine(), NOW).summary(),
            "score=1.0 DATE_LONG_AGO=1.0"
        );
        message.date = Some(NOW + 3600);
        assert_eq!(score(&message, &genuine(), NOW).total(), 0);
    }

    #[test]
    fn a_display_name_naming_another_domain_is_suspect() {
        let mut message = ordinary();
        message.from.as_mut().unwrap().name = Some("ceo@bank.example".into());
        assert_eq!(
            score(&message, &genuine(), NOW).summary(),
            "score=2.5 FROM_NAME_IS_ANOTHER_ADDRESS=2.5"
        );
        message.from.as_mut().unwrap().name = Some("Grace (grace@outside.example)".into());
        assert_eq!(score(&message, &genuine(), NOW).total(), 0);
    }

    #[test]
    fn links_to_ip_addresses_are_found_in_their_forms() {
        for link in [
            "http://192.0.2.1/x",
            "https://user@192.0.2.1:8443/",
            "https://[2001:db8::1]/a",
        ] {
            assert!(links_to_ip(link), "{link}");
        }
        for link in [
            "https://acme.example/",
            "mailto:a@192.0.2.1",
            "https://192.0.2.1.example/",
        ] {
            assert!(!links_to_ip(link), "{link}");
        }
    }
}
