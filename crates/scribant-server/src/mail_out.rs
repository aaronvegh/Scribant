//! Mail going out (spec 6.8, decision 0099): runs the `send_mail` jobs the store queues.
//!
//! Each run reads the item, composes it, signs it with its domain's DKIM key, and delivers it
//! to the recipients still waiting, through the relay or directly. Each recipient's outcome is
//! recorded; those deferred are tried again on [`delay`]'s schedule until [`GIVE_UP`] after the
//! item was sent, and then fail.

use std::sync::Arc;

use anyhow::Context as _;
use scribant_files::Files;
use scribant_model::{ObjectId, OrgId};
use scribant_smtp::client::{Credentials, Security, Session};
use scribant_smtp::compose::{self, Auto, MAX_OUTGOING, Message, Named, Part};
use scribant_smtp::outbound::{Deliverer, Delivery, Route};
use scribant_store::{Delivered, OutgoingMail, OutgoingStatus, Store, bounce_address};
use time::{Duration, OffsetDateTime};

use crate::config::{MailConfig, RelayTls};
use crate::domains::DKIM_PURPOSE;

/// How long after an item was sent its deferred recipients are tried, before they fail.
pub(crate) const GIVE_UP: Duration = Duration::days(5);

/// How long to wait before attempt `attempt` (from 1), `elapsed` after the item was sent:
/// 1, 5, 15 and 30 minutes, then hourly for the first 8 hours, then every 4 hours.
pub(crate) fn delay(attempt: u32, elapsed: Duration) -> Duration {
    match attempt {
        0 | 1 => Duration::minutes(1),
        2 => Duration::minutes(5),
        3 => Duration::minutes(15),
        4 => Duration::minutes(30),
        _ if elapsed < Duration::hours(8) => Duration::hours(1),
        _ => Duration::hours(4),
    }
}

/// Sends mail going out.
pub(crate) struct Sender {
    store: Store,
    files: Arc<Files>,
    deliverer: Deliverer,
}

impl std::fmt::Debug for Sender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sender")
            .field("deliverer", &self.deliverer)
            .finish_non_exhaustive()
    }
}

impl Sender {
    /// The sender `config` sets up, greeting other servers by `[mail] hostname`, or else
    /// `[smtp] hostname`; with neither, mail cannot go out, and there is none.
    ///
    /// # Errors
    /// As [`Sender::new`].
    pub(crate) fn from_config(
        config: &crate::config::Config,
        store: &Store,
        files: &Arc<Files>,
    ) -> anyhow::Result<Option<Arc<Self>>> {
        let hostname = config
            .mail
            .hostname
            .as_deref()
            .or_else(|| config.smtp.as_ref().map(|smtp| smtp.hostname.as_str()));
        let Some(hostname) = hostname else {
            tracing::info!(
                "mail cannot go out: neither `[mail] hostname` nor `[smtp] hostname` is set"
            );
            return Ok(None);
        };
        let sender = Self::new(store.clone(), Arc::clone(files), &config.mail, hostname)?;
        Ok(Some(Arc::new(sender)))
    }

    /// A sender as `mail` says, greeting servers as `hostname`.
    ///
    /// # Errors
    /// If the relay's password or certificate authority cannot be read, or no DNS resolver
    /// can be made.
    pub(crate) fn new(
        store: Store,
        files: Arc<Files>,
        mail: &MailConfig,
        hostname: &str,
    ) -> anyhow::Result<Self> {
        let route = match &mail.relay {
            Some(relay) => {
                let tls = Arc::new(crate::https::client_config(relay.ca_file.as_deref())?);
                let credentials = match (&relay.username, &relay.password_file) {
                    (Some(username), Some(file)) => Some(Credentials {
                        username: username.clone(),
                        password: crate::secrets::read_secret(file)
                            .with_context(|| {
                                format!("mail.relay.password_file {}", file.display())
                            })?
                            .to_string(),
                    }),
                    _ => None,
                };
                Route::Relay {
                    host: relay.host.clone(),
                    port: relay.port,
                    session: Session {
                        hello: hostname.to_owned(),
                        server: relay.host.clone(),
                        security: match relay.tls {
                            RelayTls::Starttls => Security::Required(tls),
                            RelayTls::Implicit => Security::Implicit(tls),
                        },
                        credentials,
                    },
                }
            }
            None => Route::Direct {
                port: mail.direct_port,
                hello: hostname.to_owned(),
            },
        };
        let deliverer = Deliverer::new(route, &mail.nameservers)?;
        Ok(Self {
            store,
            files,
            deliverer,
        })
    }

    /// Runs attempt `attempt` of sending `item`. Fails, to be tried again by the queue, only
    /// if the item cannot be read, composed or signed; what each recipient's server says is
    /// recorded instead.
    #[tracing::instrument(skip(self), fields(org = %org, item = %item))]
    pub(crate) async fn send(
        &self,
        org: OrgId,
        item: ObjectId,
        attempt: u32,
    ) -> Result<(), String> {
        let Some(mail) = self
            .store
            .outgoing_mail(org, item)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        let waiting: Vec<_> = mail.recipients.iter().filter(|r| !r.done).collect();
        if waiting.is_empty() {
            return Ok(());
        }
        let now = self.store.now();
        let mut outcomes = Vec::new();
        // An address that bounced again and again is not tried (decision 0099).
        let (stopped, to): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|r| r.undeliverable);
        for r in stopped {
            outcomes.push(Delivered {
                contact: r.contact,
                status: OutgoingStatus::Failed { hard: false },
                reply: None,
            });
        }
        if !to.is_empty() {
            let message = match self.message(org, &mail).await {
                Ok(message) => message,
                Err(NotMade::Failed(why)) => return Err(why),
                Err(NotMade::Unsendable(why)) => {
                    // Nothing any server says would change it.
                    for r in &to {
                        outcomes.push(Delivered {
                            contact: r.contact,
                            status: OutgoingStatus::Failed { hard: false },
                            reply: Some(why.clone()),
                        });
                    }
                    return self.record(org, &mail, attempt, outcomes, now).await;
                }
            };
            let addresses: Vec<String> = to.iter().map(|r| r.address.to_string()).collect();
            let from = bounce_address(item, mail.from.address.domain());
            let delivered = self.deliverer.deliver(&from, &addresses, &message).await;
            let expired = now - mail.sent_at >= GIVE_UP;
            for (r, delivery) in to.iter().zip(delivered) {
                let (status, reply) = match delivery {
                    Delivery::Sent(reply) => (OutgoingStatus::Sent, reply),
                    Delivery::Deferred(why) if expired => {
                        (OutgoingStatus::Failed { hard: false }, why)
                    }
                    Delivery::Deferred(why) => (OutgoingStatus::Waiting, why),
                    Delivery::Failed { reason, hard } => (OutgoingStatus::Failed { hard }, reason),
                };
                tracing::info!(contact = %r.contact, ?status, "mail going out");
                outcomes.push(Delivered {
                    contact: r.contact,
                    status,
                    reply: Some(reply),
                });
            }
        }
        self.record(org, &mail, attempt, outcomes, now).await
    }

    async fn record(
        &self,
        org: OrgId,
        mail: &OutgoingMail,
        attempt: u32,
        outcomes: Vec<Delivered>,
        now: OffsetDateTime,
    ) -> Result<(), String> {
        let next = outcomes
            .iter()
            .any(|o| o.status == OutgoingStatus::Waiting)
            .then(|| {
                let attempt = attempt + 1;
                let at = (now + delay(attempt, now - mail.sent_at)).min(mail.sent_at + GIVE_UP);
                (attempt, at.max(now))
            });
        self.store
            .record_outgoing(org, mail.item, attempt, &outcomes, next)
            .await
            .map_err(|e| e.to_string())
    }

    /// The item as a signed message.
    async fn message(&self, org: OrgId, mail: &OutgoingMail) -> Result<Vec<u8>, NotMade> {
        let mut attachments = Vec::new();
        let mut size = 0usize;
        for &file in &mail.attachments {
            if let Some(part) = self.part(org, mail.item, file, &mut size).await? {
                attachments.push(part);
            }
        }
        let mut images = Vec::new();
        for &file in &mail.images {
            if let Some(part) = self.part(org, mail.item, file, &mut size).await? {
                images.push((file.to_string(), part));
            }
        }
        let named = |n: &scribant_store::Named| Named {
            name: n.name.clone(),
            address: n.address.to_string(),
        };
        let message = Message {
            from: named(&mail.from),
            to: mail.to.iter().map(named).collect(),
            cc: mail.cc.iter().map(named).collect(),
            reply_to: Vec::new(),
            subject: mail.subject.clone(),
            body: mail.body.clone(),
            date: mail.sent_at.unix_timestamp(),
            message_id: mail.message_id.clone(),
            in_reply_to: mail.in_reply_to.clone(),
            references: mail.references.clone(),
            auto: match mail.auto.as_deref() {
                Some("away") => Some(Auto::Replied),
                Some("forwarded") => Some(Auto::Generated),
                _ => None,
            },
            attachments,
            images,
        };
        let raw = compose::compose(&message).map_err(|e| NotMade::Unsendable(e.to_string()))?;
        if raw.len() > MAX_OUTGOING {
            return Err(NotMade::Unsendable(format!(
                "the message is {} bytes, more than the {MAX_OUTGOING} mail going out may be",
                raw.len()
            )));
        }
        let domain = mail.from.address.domain();
        let key = self
            .store
            .active_dkim_key(org, domain)
            .await
            .map_err(|e| NotMade::Failed(e.to_string()))?
            .ok_or_else(|| NotMade::Unsendable(format!("{domain} has no DKIM key")))?;
        let private = self
            .files
            .open_secret(org, key.key_version, DKIM_PURPOSE, key.domain, &key.sealed)
            .await
            .map_err(|e| NotMade::Failed(format!("the DKIM key of {domain} did not open: {e}")))?;
        compose::sign(&raw, domain, &key.selector, &private)
            .map_err(|e| NotMade::Unsendable(format!("signing for {domain}: {e}")))
    }

    async fn part(
        &self,
        org: OrgId,
        item: ObjectId,
        file: ObjectId,
        size: &mut usize,
    ) -> Result<Option<Part>, NotMade> {
        let Some((name, media_type, content)) = self
            .files
            .outgoing_file(org, item, file, MAX_OUTGOING.saturating_sub(*size) as u64)
            .await
            .map_err(|e| match e {
                // Too large: no retry makes it smaller.
                scribant_files::FilesError::Invalid(why) => NotMade::Unsendable(why),
                other => NotMade::Failed(other.to_string()),
            })?
        else {
            return Ok(None);
        };
        *size += content.len();
        Ok(Some(Part {
            name,
            media_type,
            content,
        }))
    }
}

/// Why a message was not made.
enum NotMade {
    /// It cannot be sent at all, whoever it is to.
    Unsendable(String),
    /// Something failed that may not fail again: the job is tried again.
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_slow_down_then_settle() {
        let at = |attempt, hours| delay(attempt, Duration::hours(hours));
        assert_eq!(at(1, 0), Duration::minutes(1));
        assert_eq!(at(2, 0), Duration::minutes(5));
        assert_eq!(at(3, 0), Duration::minutes(15));
        assert_eq!(at(4, 0), Duration::minutes(30));
        assert_eq!(at(5, 1), Duration::hours(1));
        assert_eq!(at(12, 7), Duration::hours(1));
        assert_eq!(at(13, 8), Duration::hours(4));
    }
}
