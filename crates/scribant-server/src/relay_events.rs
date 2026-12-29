//! Mailgun's delivery events (spec 6.8, decision 0102).
//!
//! Mailgun takes mail from the server and reports what became of each recipient by posting
//! JSON to `/mail/relay/mailgun`, signed with the domain's HTTP webhook signing key. A
//! permanent failure is recorded as a bounce would be: the recipient is marked failed, and a
//! hard one counts against its contact. Anything else is acknowledged and passed over.
//!
//! Anyone can post here, so nothing is believed before its signature is checked, an event more
//! than [`WINDOW`] old or ahead is refused, and each token is taken once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::post;
use ring::hmac;
use scribant_model::{EmailAddress, ObjectId};
use scribant_smtp::relay_events::{self, Event, Outcome};
use scribant_store::Store;
use uuid::Uuid;

/// How far an event's timestamp may be from now, in seconds: Mailgun posts an event again, as
/// it was signed, for 8 hours while the server cannot take it. Recording one twice changes
/// nothing, and its token is taken once.
pub(crate) const WINDOW: i64 = 9 * 60 * 60;

/// The most of an event read, in octets. Mailgun's are a few kilobytes.
const MAX_BODY: usize = 256 * 1024;

/// Checks and records Mailgun's events.
pub(crate) struct Mailgun {
    store: Store,
    files: Arc<scribant_files::Files>,
    key: hmac::Key,
    /// Tokens taken in the last [`WINDOW`], with their timestamps.
    seen: Mutex<HashMap<String, i64>>,
}

impl Mailgun {
    /// Mailgun's events as `config` says: `None` unless `[mail.relay.mailgun]` is set.
    ///
    /// # Errors
    /// If the signing key cannot be read.
    pub(crate) fn from_config(
        config: &crate::config::Config,
        store: &Store,
        files: &Arc<scribant_files::Files>,
    ) -> anyhow::Result<Option<Arc<Self>>> {
        use anyhow::Context as _;
        let Some(events) = config.mail.relay.as_ref().and_then(|r| r.mailgun.as_ref()) else {
            return Ok(None);
        };
        let key = crate::secrets::read_secret(&events.signing_key_file).with_context(|| {
            format!(
                "mail.relay.mailgun.signing_key_file {}",
                events.signing_key_file.display()
            )
        })?;
        Ok(Some(Arc::new(Self::new(
            store.clone(),
            Arc::clone(files),
            &key,
        ))))
    }

    /// Checks Mailgun's events with `signing_key`.
    pub(crate) fn new(store: Store, files: Arc<scribant_files::Files>, signing_key: &str) -> Self {
        Self {
            store,
            files,
            key: hmac::Key::new(hmac::HMAC_SHA256, signing_key.as_bytes()),
            seen: Mutex::new(HashMap::new()),
        }
    }

    /// Whether `event` is Mailgun's, recent, and not seen before; it is remembered if so.
    fn genuine(&self, event: &Event, now: i64) -> Result<(), StatusCode> {
        if hmac::verify(
            &self.key,
            event.signed.text.as_bytes(),
            &event.signed.signature,
        )
        .is_err()
        {
            tracing::warn!("a relay event with a bad signature was refused");
            return Err(StatusCode::UNAUTHORIZED);
        }
        if (now - event.signed.timestamp).abs() > WINDOW {
            tracing::warn!(
                timestamp = event.signed.timestamp,
                "a stale relay event was refused"
            );
            // Not Acceptable: Mailgun does not post it again.
            return Err(StatusCode::NOT_ACCEPTABLE);
        }
        let mut seen = self
            .seen
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        seen.retain(|_, at| (now - *at).abs() <= WINDOW);
        if seen
            .insert(event.signed.token.clone(), event.signed.timestamp)
            .is_some()
        {
            tracing::info!("a relay event seen already was passed over");
            return Err(StatusCode::OK);
        }
        Ok(())
    }

    /// Records a permanent failure. Fails, for Mailgun to post again, only if the database
    /// does.
    async fn record(&self, event: &Event, hard: bool) -> Result<(), StatusCode> {
        let Some((local, domain)) = event.message_id.rsplit_once('@') else {
            return Ok(());
        };
        let (Ok(item), Ok(recipient)) = (
            Uuid::parse_str(local).map(ObjectId::from_uuid),
            EmailAddress::parse(&event.recipient),
        ) else {
            tracing::info!("a relay event for mail Scribant did not send was passed over");
            return Ok(());
        };
        let unavailable = |error: scribant_store::StoreError| {
            tracing::error!(%error, "recording a relay event failed");
            StatusCode::SERVICE_UNAVAILABLE
        };
        let Some(org) = self
            .store
            .org_for_mail_domain(domain)
            .await
            .map_err(unavailable)?
        else {
            tracing::info!("a relay event for another domain was passed over");
            return Ok(());
        };
        let failed = [(recipient, hard, event.words.clone())];
        match self
            .store
            .record_bounce(org, item, &failed)
            .await
            .map_err(unavailable)?
        {
            Some(bounced) => {
                tracing::info!(org = %org, item = %item, hard, "the relay could not deliver");
                if bounced.news
                    && let Err(error) = self.notice(org, event, bounced).await
                {
                    // The recipient is marked failed all the same; only the notice is lost.
                    tracing::error!(org = %org, item = %item, %error, "keeping a notice of the failure failed");
                }
            }
            None => {
                tracing::info!(org = %org, "a relay event for an item not sent outside was passed over");
            }
        }
        Ok(())
    }
}

impl Mailgun {
    /// Keeps a notice of the failure in the item's conversation, for the mailbox that sent it,
    /// so that its sender finds it in their Inbox, as a bounce report would be (decision 0102).
    async fn notice(
        &self,
        org: scribant_model::OrgId,
        event: &Event,
        bounced: scribant_store::Bounced,
    ) -> anyhow::Result<()> {
        let raw = relay_events::notice(
            event,
            bounced.mailbox.as_str(),
            &bounced.subject,
            &bounced.message_id,
        )?;
        let original = self
            .files
            .seal_received(org, "message.eml", "message/rfc822", &raw)
            .await?;
        let (body, _) = scribant_model::rich_text::from_plain(&relay_events::notice_text(
            &event.recipient,
            &event.words,
        ));
        let mail = scribant_store::ReceivedMail {
            from: scribant_store::Named {
                address: EmailAddress::parse(relay_events::NOTICE_FROM.1)?,
                name: Some(relay_events::NOTICE_FROM.0.to_owned()),
            },
            to: vec![scribant_store::Named {
                address: bounced.mailbox.clone(),
                name: None,
            }],
            cc: Vec::new(),
            reply_to: Vec::new(),
            recipients: vec![bounced.mailbox],
            subject: relay_events::notice_subject(&bounced.subject),
            body,
            message_id: None,
            answers: vec![bounced.message_id],
            checks: relay_events::NOTICE_CHECKS.to_owned(),
            quarantine: None,
            original,
            html: None,
            remote_images: Vec::new(),
            attachments: Vec::new(),
            more_attachments: 0,
            automatic: true,
        };
        self.files.receive_mail(org, mail).await?;
        Ok(())
    }
}

async fn event(State(mailgun): State<Arc<Mailgun>>, body: Bytes) -> StatusCode {
    let Some(event) = relay_events::read(&body) else {
        tracing::warn!(
            octets = body.len(),
            "a post that is not a relay event was refused"
        );
        return StatusCode::NOT_ACCEPTABLE;
    };
    let now = mailgun.store.now().unix_timestamp();
    if let Err(status) = mailgun.genuine(&event, now) {
        return status;
    }
    let result = match event.outcome {
        Outcome::Failed { hard } => mailgun.record(&event, hard).await,
        // Mailgun tries again, and reports a permanent failure if it gives up.
        Outcome::Deferred => {
            tracing::info!(words = %event.words, "the relay will try again");
            Ok(())
        }
        Outcome::Other => {
            tracing::info!("a relay event with nothing to record was passed over");
            Ok(())
        }
    };
    match result {
        Ok(()) => StatusCode::OK,
        Err(status) => {
            // Taken back, so that Mailgun's next post of it is not passed over.
            if let Ok(mut seen) = mailgun.seen.lock() {
                seen.remove(&event.signed.token);
            }
            status
        }
    }
}

/// The route Mailgun posts to.
pub(crate) fn routes(mailgun: Arc<Mailgun>) -> Router {
    Router::new()
        .route("/mail/relay/mailgun", post(event))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(mailgun)
}
