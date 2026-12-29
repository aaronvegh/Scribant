//! Delivery (spec 6.8, decision 0098): the gateway's side of the session, over the store and
//! the file service. A recipient is accepted only if a verified domain routes it to an org and
//! a mailbox there has its address, or it is the bounce address of an item the org sent
//! outside (decision 0099); then what a report says failed is recorded, and the report is kept
//! in the item's conversation, for its sender. A message is scanned for malware, checked, read, scored and
//! stored for each org it reaches; what it becomes is decided here, and the store makes sure it
//! can only ever be external mail to the org's own mailboxes.

use std::collections::BTreeMap;
use std::sync::Arc;

use scribant_files::Files;
use scribant_model::{EmailAddress, OrgId};
use scribant_store::{Named, Quarantine, ReceivedFile, ReceivedMail, Store, StoreError};

use crate::checks::{Authentication, Checker};
use crate::clamav::{Clamd, Scan};
use crate::command::Mailbox;
use crate::message::{self, Incoming};
use crate::reply::Reply;
use crate::session::{Envelope, Gateway, Recipient};
use crate::spam;

/// The longest `checks` an item keeps: the field's limit.
const MAX_CHECKS: usize = 4000;

/// An accepted recipient: its org, and its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// The org a verified domain routes it to.
    pub org: OrgId,
    /// The address.
    pub address: EmailAddress,
}

/// The gateway, delivering to the instance's orgs.
pub struct Delivery {
    store: Store,
    files: Arc<Files>,
    checker: Checker,
    clamd: Option<Clamd>,
}

impl Delivery {
    /// Delivery over `store` and `files`, checking with `checker` and, if `clamd` is given,
    /// scanning with it. A server with no ClamAV does not scan, and its items say so.
    #[must_use]
    pub fn new(store: Store, files: Arc<Files>, checker: Checker, clamd: Option<Clamd>) -> Self {
        Self {
            store,
            files,
            checker,
            clamd,
        }
    }
}

fn address_of(mailbox: &Mailbox) -> Option<EmailAddress> {
    format!("{}@{}", mailbox.local, mailbox.domain).parse().ok()
}

/// A media type the file type takes, or `application/octet-stream`.
fn media_type(text: &str) -> String {
    let ok = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"!#$&^_.+-".contains(&b))
    };
    match text.split_once('/') {
        Some((kind, sub)) if ok(kind) && ok(sub) && text.len() <= 255 => text.to_owned(),
        _ => "application/octet-stream".to_owned(),
    }
}

/// What becomes of a message, once read and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    /// Refused during the session.
    Refuse(Reply),
    /// Stored, perhaps held.
    Store {
        quarantine: Option<Quarantine>,
        checks: String,
    },
}

/// Decides what becomes of `incoming`, from what the checks found and what the scan did, at
/// `now`, in seconds since 1970, by the store's clock.
fn verdict(
    incoming: &Incoming,
    checks: Option<&Authentication>,
    scanned: &str,
    now: i64,
) -> Verdict {
    let Some(auth) = checks else {
        // Unreadable to the checks: kept, but held.
        return Verdict::Store {
            quarantine: Some(Quarantine::Failed),
            checks: format!("checks=failed; {scanned}"),
        };
    };
    if auth.must_refuse() {
        return Verdict::Refuse(Reply::new(
            550,
            "5.7.1",
            "Rejected: the sender's domain asks that mail failing DMARC be refused",
        ));
    }
    let score = spam::score(incoming, auth, now);
    let quarantine = if auth.is_forged() {
        Some(Quarantine::Forged)
    } else if score.is_spam() {
        Some(Quarantine::Spam)
    } else {
        None
    };
    let mut checks = format!("{}; {}; {scanned}", auth.header.trim(), score.summary());
    if checks.chars().count() > MAX_CHECKS {
        checks = checks.chars().take(MAX_CHECKS).collect();
    }
    Verdict::Store { quarantine, checks }
}

/// What was decided for a message to be stored.
#[derive(Clone)]
struct Decided {
    from: Named,
    quarantine: Option<Quarantine>,
    checks: String,
    /// Whether it was sent by itself: its headers say so, it has no sender, or it is a bounce.
    automatic: bool,
}

/// A message read as a delivery status report, if it is one, with what was decided for it.
struct Report<'a> {
    /// The recipients it says failed.
    failed: Vec<(EmailAddress, bool, String)>,
    /// The item of the org's it returns, by its `Message-ID`.
    returned: Option<scribant_model::ObjectId>,
    message: &'a [u8],
    incoming: &'a Incoming,
    decided: &'a Decided,
}

/// The recipients a report says failed, for [`Store::record_bounce`]: each address, whether
/// it failed for good, and the server's words or else the status.
fn failed_in(report: Option<&crate::report::Report>) -> Vec<(EmailAddress, bool, String)> {
    report
        .map(|r| r.recipients.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|r| r.action == crate::report::Action::Failed)
        .filter_map(|r| {
            Some((
                r.address.parse().ok()?,
                r.is_hard(),
                r.diagnostic.clone().unwrap_or_else(|| r.status.clone()),
            ))
        })
        .collect()
}

fn named(person: &message::Named) -> Option<Named> {
    Some(Named {
        address: person.address.parse().ok()?,
        name: person.name.clone(),
    })
}

impl Delivery {
    /// Records a bounce of `item` for `org` from `report`, and keeps the report in the item's
    /// conversation as automatic mail: for `recipients`, or else for the mailbox that sent it.
    /// Whether it was a bounce of the org's mail at all.
    async fn bounced(
        &self,
        org: OrgId,
        item: scribant_model::ObjectId,
        report: &Report<'_>,
        recipients: Option<&[EmailAddress]>,
    ) -> Result<bool, Reply> {
        let (mailbox, message_id) = match self.store.record_bounce(org, item, &report.failed).await
        {
            Ok(Some(bounced)) => (bounced.mailbox, bounced.message_id),
            Ok(None) => return Ok(false),
            Err(error) => {
                tracing::error!(org = %org, %error, "recording a bounce failed");
                return Err(try_later());
            }
        };
        tracing::info!(org = %org, item = %item, failed = report.failed.len(), "bounce received");
        let mut answering = report.incoming.clone();
        answering.answers.insert(0, message_id);
        let decided = Decided {
            automatic: true,
            ..report.decided.clone()
        };
        let recipients = recipients.map_or_else(|| vec![mailbox], <[EmailAddress]>::to_vec);
        let stored = self
            .store_for(org, report.message, &answering, &decided, recipients)
            .await;
        refused(org, stored).map_or(Ok(true), Err)
    }

    async fn scan(&self, message: &[u8]) -> Result<&'static str, Reply> {
        let Some(clamd) = &self.clamd else {
            return Ok("scan=none");
        };
        match clamd.scan(message).await {
            Ok(Scan::Clean) => Ok("scan=clean"),
            Ok(Scan::Found(name)) => {
                tracing::warn!(malware = %name, "malware refused");
                Err(Reply::new(
                    554,
                    "5.7.1",
                    "Rejected: the message holds malware",
                ))
            }
            Err(error) => {
                // Held, not delivered, while scanning is down (decision 0098).
                tracing::error!(%error, "ClamAV could not scan; mail is held");
                Err(Reply::new(
                    451,
                    "4.7.1",
                    "Cannot scan the message just now, try again later",
                ))
            }
        }
    }

    /// Seals the message's files for `org` and stores it there.
    async fn store_for(
        &self,
        org: OrgId,
        raw: &[u8],
        incoming: &Incoming,
        decided: &Decided,
        recipients: Vec<EmailAddress>,
    ) -> Result<(), scribant_files::FilesError> {
        let original = self
            .files
            .seal_received(org, "message.eml", "message/rfc822", raw)
            .await?;
        let html = match &incoming.html {
            Some(html) => Some(
                self.files
                    .seal_received(org, "message.html", "text/html", html.html.as_bytes())
                    .await?,
            ),
            None => None,
        };
        let mut attachments: Vec<ReceivedFile> = Vec::with_capacity(incoming.attachments.len());
        for a in &incoming.attachments {
            attachments.push(
                self.files
                    .seal_received(org, &a.name, &media_type(&a.content_type), &a.content)
                    .await?,
            );
        }
        let (body, _) = scribant_model::rich_text::from_plain(&incoming.text);
        let mail = ReceivedMail {
            from: decided.from.clone(),
            to: incoming.to.iter().filter_map(named).collect(),
            cc: incoming.cc.iter().filter_map(named).collect(),
            reply_to: incoming.reply_to.iter().filter_map(named).collect(),
            recipients,
            subject: incoming.subject.clone(),
            body,
            message_id: incoming.message_id.clone(),
            answers: incoming.answers.clone(),
            checks: decided.checks.clone(),
            quarantine: decided.quarantine,
            original,
            html,
            remote_images: incoming
                .html
                .as_ref()
                .map(|h| h.remote_images.clone())
                .unwrap_or_default(),
            attachments,
            more_attachments: incoming.attachment_count - incoming.attachments.len(),
            automatic: decided.automatic,
        };
        self.files.receive_mail(org, mail).await?;
        Ok(())
    }
}

fn try_later() -> Reply {
    Reply::new(
        451,
        "4.3.0",
        "Cannot store the message just now, try again later",
    )
}

/// The reply for a message that could not be stored for `org`, if it could not.
fn refused(org: OrgId, stored: Result<(), scribant_files::FilesError>) -> Option<Reply> {
    match stored {
        Ok(()) => None,
        Err(scribant_files::FilesError::Store(StoreError::MailRefused(why))) => {
            tracing::info!(org = %org, %why, "mail refused");
            Some(Reply::new(550, "5.7.1", format!("Rejected: {why}")))
        }
        Err(error) => {
            tracing::error!(org = %org, %error, "storing mail failed");
            Some(try_later())
        }
    }
}

impl Gateway for Delivery {
    type Recipient = Accepted;

    async fn recipient(&self, mailbox: &Mailbox) -> Recipient<Accepted> {
        let Some(address) = address_of(mailbox) else {
            return Recipient::Unknown;
        };
        let org = match self.store.org_for_mail_domain(address.domain()).await {
            Ok(Some(org)) => org,
            Ok(None) => return Recipient::NotOurs,
            Err(error) => {
                tracing::error!(%error, "looking up a mail domain failed");
                return Recipient::TryLater;
            }
        };
        if let Some(item) = scribant_store::bounced_item(address.local()) {
            // Only for mail the org sent outside.
            return match self.store.outgoing_mail(org, item).await {
                Ok(Some(_)) => Recipient::Accept(Accepted { org, address }),
                Ok(None) => Recipient::Unknown,
                Err(error) => {
                    tracing::error!(%error, "looking up mail sent outside failed");
                    Recipient::TryLater
                }
            };
        }
        match self
            .store
            .mailbox_for_external_address(org, address.as_str())
            .await
        {
            Ok(Some(_)) => Recipient::Accept(Accepted { org, address }),
            Ok(None) => Recipient::Unknown,
            Err(error) => {
                tracing::error!(%error, "looking up a mail address failed");
                Recipient::TryLater
            }
        }
    }

    async fn receive(&self, envelope: Envelope<Accepted>, message: Vec<u8>) -> Reply {
        let scanned = match self.scan(&message).await {
            Ok(scanned) => scanned,
            Err(reply) => return reply,
        };
        let checks = self
            .checker
            .check(
                envelope.peer,
                &envelope.helo,
                envelope.from.as_ref(),
                &message,
            )
            .await;
        let Some(incoming) = message::read(&message) else {
            return Reply::new(550, "5.6.0", "Rejected: this is not a message");
        };
        // Mail is from someone: its From, or for want of one its sender.
        let from = incoming.from.as_ref().and_then(named).or_else(|| {
            let from = envelope.from.as_ref()?;
            Some(Named {
                address: address_of(from)?,
                name: None,
            })
        });
        let Some(from) = from else {
            return Reply::new(550, "5.6.0", "Rejected: the message says nobody sent it");
        };
        let (quarantine, mut checks) = match verdict(
            &incoming,
            checks.as_ref(),
            scanned,
            self.store.now().unix_timestamp(),
        ) {
            Verdict::Refuse(reply) => return reply,
            Verdict::Store { quarantine, checks } => (quarantine, checks),
        };
        if envelope.tls {
            checks.push_str("; tls=yes");
        } else {
            checks.push_str("; tls=no");
        }
        let decided = Decided {
            from,
            quarantine,
            checks,
            automatic: incoming.automatic || envelope.from.is_none(),
        };
        let mut by_org: BTreeMap<OrgId, Vec<EmailAddress>> = BTreeMap::new();
        let mut bounces = Vec::new();
        for accepted in envelope.recipients {
            match scribant_store::bounced_item(accepted.address.local()) {
                Some(item) => bounces.push((accepted.org, item)),
                None => by_org
                    .entry(accepted.org)
                    .or_default()
                    .push(accepted.address),
            }
        }
        let report = crate::report::read(&message);
        let report = Report {
            failed: failed_in(report.as_ref()),
            // What a report sent to a mailbox's own address returns, if the org sent it.
            returned: report
                .as_ref()
                .and_then(|r| r.message_id.as_deref())
                .and_then(|id| id.split_once('@'))
                .and_then(|(local, _)| local.parse::<scribant_model::ObjectId>().ok()),
            message: &message,
            incoming: &incoming,
            decided: &decided,
        };
        for (org, item) in bounces {
            if let Err(reply) = self.bounced(org, item, &report, None).await {
                return reply;
            }
        }
        for (org, recipients) in by_org {
            if let Some(item) = report.returned {
                match self.bounced(org, item, &report, Some(&recipients)).await {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(reply) => return reply,
                }
            }
            let stored = self
                .store_for(org, &message, &incoming, &decided, recipients)
                .await;
            if let Some(reply) = refused(org, stored) {
                return reply;
            }
        }
        Reply::new(250, "2.0.0", "Delivered")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{DmarcPolicy, Outcome};

    fn auth(spf: Outcome, dmarc: Outcome, policy: DmarcPolicy) -> Authentication {
        Authentication {
            spf,
            dkim: Outcome::Pass,
            dkim_domains: vec![],
            arc: Outcome::None,
            dmarc,
            dmarc_policy: policy,
            from_domain: "outside.example".into(),
            header: "mx.acme.example; spf=pass".into(),
        }
    }

    /// The time the tests check at: the message's own date, Fri, 20 Nov 2026 10:00:00 UTC.
    const NOW: i64 = 1_795_168_800;

    fn incoming() -> Incoming {
        message::read(
            b"From: g@outside.example\r\nSubject: Hi\r\nMessage-ID: <1@x>\r\nDate: Fri, 20 Nov 2026 10:00:00 +0000\r\n\r\nHello\r\n",
        )
        .unwrap()
    }

    #[test]
    fn forgeries_under_reject_are_refused_and_others_held() {
        let refused = verdict(
            &incoming(),
            Some(&auth(Outcome::Pass, Outcome::Fail, DmarcPolicy::Reject)),
            "scan=clean",
            NOW,
        );
        assert!(matches!(refused, Verdict::Refuse(r) if r.is_permanent()));
        for (spf, dmarc) in [
            (Outcome::Pass, Outcome::Fail),
            (Outcome::Fail, Outcome::None),
        ] {
            let held = verdict(
                &incoming(),
                Some(&auth(spf, dmarc, DmarcPolicy::None)),
                "scan=clean",
                NOW,
            );
            assert!(
                matches!(
                    held,
                    Verdict::Store {
                        quarantine: Some(Quarantine::Forged),
                        ..
                    }
                ),
                "{held:?}"
            );
        }
    }

    #[test]
    fn genuine_mail_is_delivered_with_what_was_found() {
        let v = verdict(
            &incoming(),
            Some(&auth(Outcome::Pass, Outcome::Pass, DmarcPolicy::Reject)),
            "scan=clean",
            NOW,
        );
        let Verdict::Store { quarantine, checks } = v else {
            panic!("{v:?}")
        };
        assert_eq!(quarantine, None);
        assert!(
            checks.starts_with("mx.acme.example; spf=pass; score="),
            "{checks}"
        );
        assert!(checks.ends_with("; scan=clean"));
    }

    #[test]
    fn mail_the_checks_cannot_read_is_held() {
        assert!(matches!(
            verdict(&incoming(), None, "scan=none", NOW),
            Verdict::Store {
                quarantine: Some(Quarantine::Failed),
                ..
            }
        ));
    }

    #[test]
    fn media_types_are_kept_only_in_the_files_form() {
        assert_eq!(media_type("application/pdf"), "application/pdf");
        assert_eq!(media_type("image/svg+xml"), "image/svg+xml");
        for bad in [
            "text",
            "Text/Plain",
            "a/b c",
            "/x",
            "x/",
            "text/html;charset=utf-8",
        ] {
            assert_eq!(media_type(bad), "application/octet-stream", "{bad}");
        }
    }
}
