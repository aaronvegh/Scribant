//! Mail coming in from the internet (spec 6.8, decision 0098).
//!
//! The SMTP gateway acts for the instance, not for a person, so these functions take an org and
//! no actor, and do only what receiving mail needs. An item from outside is written by the
//! platform, in Mail's name, from the sender's external contact: the contact is its creator and
//! owner, as a member is of the mail they send. A contact never signs in, so that owns nothing
//! anyone can use; and the audit log shows where the item came from.
//!
//! The store makes these hold, whatever the gateway asks:
//!
//! - the item is from an external contact, and marked external;
//! - it is addressed only to the org's own mailboxes, by their audiences, and to contacts;
//! - its files are its own, new, and in the org's Attachments container.
//!
//! The contact, the files and the item are made in one transaction, so a failure leaves nothing.

use std::collections::BTreeSet;

use scribant_authz::Subject;
use scribant_model::{
    AnnotationId, EmailAddress, Namespace, Object, ObjectId, PrincipalId, builtin,
};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::{Authz, load_catalog};
use crate::audit;
use crate::context::PermissionContext;
use crate::direct::Fixed;
use crate::error::{Result, StoreError};
use crate::field_grants;
use crate::jobs::{self, JobKind};
use crate::journal::{AnnotationTag, Change, Reach};
use crate::mail_domains::{check_mail_domain, mailbox_at};
use crate::notifications::{Reason, Trigger};
use scribant_model::validate_body;

use crate::objects::{self, decl_of, fetch, record_history};
use crate::rows::object_columns;
use crate::write::Write;

/// How long a quarantined item waits to be released before it is deleted (decision 0098).
pub const QUARANTINE_DAYS: i64 = 30;

/// Someone a message names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Their address.
    pub address: EmailAddress,
    /// Their display name, if the message gives one.
    pub name: Option<String>,
}

/// Why an item is held (decision 0098).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quarantine {
    /// It scored as spam.
    Spam,
    /// Its sender's domain says it did not send it: DMARC failed, or SPF did outright.
    Forged,
    /// It could not be checked as it should be.
    Failed,
}

impl Quarantine {
    /// The value of the item's `quarantine` field.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Forged => "forged",
            Self::Failed => "failed",
        }
    }
}

/// One file of a message, its content already sealed and stored by the file service.
#[derive(Debug, Clone)]
pub struct ReceivedFile {
    /// Its blob.
    pub blob: crate::files::NewBlob,
    /// Its name.
    pub name: String,
    /// Its media type.
    pub media_type: String,
}

/// A message for one org, read and checked.
#[derive(Debug, Clone)]
pub struct ReceivedMail {
    /// Its sender.
    pub from: Named,
    /// Its `To`.
    pub to: Vec<Named>,
    /// Its `Cc`.
    pub cc: Vec<Named>,
    /// Its `Reply-To`: where its sender asks for answers to go.
    pub reply_to: Vec<Named>,
    /// The addresses in this org the envelope delivers it to. Each must have a mailbox.
    pub recipients: Vec<EmailAddress>,
    /// Its subject, perhaps empty.
    pub subject: String,
    /// Its body, as rich text.
    pub body: Value,
    /// Its `Message-ID`, without angle brackets.
    pub message_id: Option<String>,
    /// The ids it answers, the likeliest first.
    pub answers: Vec<String>,
    /// What the checks found, as kept on the item.
    pub checks: String,
    /// Why it is held, if it is.
    pub quarantine: Option<Quarantine>,
    /// The message exactly as it came.
    pub original: ReceivedFile,
    /// Its sanitised HTML, if it had any.
    pub html: Option<ReceivedFile>,
    /// The remote images the HTML names: `https` addresses, each once, at most 200.
    pub remote_images: Vec<String>,
    /// Its attachments.
    pub attachments: Vec<ReceivedFile>,
    /// How many more attachments it had, kept only in the original.
    pub more_attachments: usize,
    /// Whether it was sent by itself, not by a person, which out-of-office never answers
    /// (decision 0099).
    pub automatic: bool,
}

/// What receiving made.
#[derive(Debug, Clone)]
pub struct Received {
    /// The item.
    pub item: Object,
    /// Blobs the org already held the same content of, which the file service may delete.
    pub duplicates: Vec<Uuid>,
}

impl Store {
    /// The org a verified mail domain belongs to, across the instance: for routing mail coming
    /// in (decision 0098). A name that is not a domain is not found.
    ///
    /// # Errors
    /// If the database fails.
    #[tracing::instrument(skip(self))]
    pub async fn org_for_mail_domain(&self, name: &str) -> Result<Option<scribant_model::OrgId>> {
        let Ok(name) = check_mail_domain(name) else {
            return Ok(None);
        };
        let org: Option<Uuid> =
            sqlx::query_scalar("SELECT org_id FROM mail_routes WHERE name = $1")
                .bind(&name)
                .fetch_optional(&self.pool)
                .await?;
        Ok(org.map(scribant_model::OrgId::from_uuid))
    }

    /// Stores a message from outside as a mail item of `org` (decision 0098): finds or makes
    /// the contacts it names, makes its files, and writes the item in Mail's name, from the
    /// sender's contact. It joins the conversation of an item it answers, if one is found by
    /// `Message-ID`. Unless it is quarantined, the people of each mailbox it reaches are told,
    /// and Mail's rules run for it. A quarantined item waits [`QUARANTINE_DAYS`] to be released.
    ///
    /// # Errors
    /// [`StoreError::MailRefused`] if the sender is on one of the org's own domains, a
    /// recipient has no mailbox, or there is no recipient; otherwise if the body is invalid or
    /// the database fails.
    #[tracing::instrument(skip(self, mail), fields(org = %org))]
    pub async fn receive_mail(
        &self,
        org: scribant_model::OrgId,
        mail: ReceivedMail,
    ) -> Result<Received> {
        if mail.recipients.is_empty() {
            return Err(StoreError::MailRefused("mail with no recipient".into()));
        }
        let (mut tx, now) = self.begin_write(org).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let sender = contact_for(&mut tx, org, None, &mail.from, now).await?;
        let mail_app: Namespace = builtin::MAIL_APP
            .parse()
            .map_err(|e| StoreError::Corrupt(format!("Mail's namespace: {e}")))?;
        let ctx = PermissionContext::for_app(org, sender, mail_app.clone());
        let authz = Authz {
            catalog: load_catalog(&mut tx, &registry).await?,
            // A contact holds nothing: everything here is the platform's doing.
            subject: Subject {
                user: sender,
                active: false,
                principals: BTreeSet::from([sender]),
                org_roles: BTreeSet::new(),
            },
            policy: scribant_authz::SpaceCreation::Admins,
            now,
            app: Some(mail_app),
            archived: std::sync::Arc::new(crate::access::archived_spaces(&mut tx).await?),
        };
        let mut write = Write {
            tx,
            ctx,
            now,
            registry,
            authz,
            seq: None,
            notified: BTreeSet::new(),
        };
        let received = write.receive_mail(sender, mail).await?;
        write.commit().await?;
        Ok(received)
    }

    /// Deletes a quarantined item nobody released in time: trashes it, as deleting does
    /// (decision 0098). Does nothing if it was released, or is gone.
    pub(crate) async fn expire_quarantine(
        &self,
        org: scribant_model::OrgId,
        item: ObjectId,
    ) -> Result<()> {
        let (mut tx, now) = self.begin_write(org).await?;
        let row = sqlx::query(
            "SELECT o.created_by FROM objects o \
             JOIN object_fields f ON f.object_id = o.id AND f.org_id = o.org_id AND f.field = 'quarantine' \
             WHERE o.id = $1 AND o.state = 'live' AND o.type_name = $2 \
             AND NOT EXISTS (SELECT 1 FROM annotations a WHERE a.object_id = o.id AND a.kind = $3)",
        )
        .bind(item.as_uuid())
        .bind(builtin::mail_item().as_str())
        .bind(builtin::mail_released().as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.commit().await?;
            return Ok(());
        };
        let sender = PrincipalId::from_uuid(row.try_get("created_by")?);
        let registry = Self::load_registry(&mut tx).await?;
        trash_held(&mut tx, &registry, org, item, sender, now, "expired").await?;
        tx.commit().await?;
        tracing::info!(org = %org, item = %item, "quarantined mail expired");
        Ok(())
    }
}

/// Trashes a quarantined item, as deleting does, in its sender's name: when nobody released it in
/// time, or when one of its mailbox's people deletes it (decisions 0098, 0100).
async fn trash_held(
    tx: &mut Transaction<'_, Postgres>,
    registry: &scribant_model::TypeRegistry,
    org: scribant_model::OrgId,
    item: ObjectId,
    sender: PrincipalId,
    now: time::OffsetDateTime,
    why: &str,
) -> Result<()> {
    let rows = sqlx::query(concat!(
        "UPDATE objects SET state = 'trashed', trashed_at = $2, trashed_by = $3, trash_root = $1, ",
        "version = version + 1, modified_at = $2, modified_by = $3 WHERE id = $1 AND state = 'live' RETURNING ",
        object_columns!()
    ))
    .bind(item.as_uuid())
    .bind(now)
    .bind(sender.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    crate::attachments::refresh_from(tx, item).await?;
    for row in &rows {
        let object = crate::rows::object(row)?;
        let decl = decl_of(registry, &object.type_ref)?;
        record_history(
            tx,
            &decl,
            &object,
            "trash",
            json!({ "state": { "old": "live", "new": "trashed" } }),
        )
        .await?;
        crate::journal::record(
            tx,
            org,
            Some(sender),
            Change {
                kind: "trash",
                object: Some(&object),
                principal: None,
                reach: Reach::None,
                properties: Some(vec!["state".to_owned()]),
                details: json!({ "with": item, "quarantine": why }),
            },
        )
        .await?;
    }
    Ok(())
}

/// The contact with `named`'s address, made if it is new. An address on one of the org's own
/// domains is refused when it is the sender's, since nobody outside may send as the org; and
/// is not a contact when a message merely names it.
async fn contact_for(
    tx: &mut Transaction<'_, Postgres>,
    org: scribant_model::OrgId,
    made_by: Option<PrincipalId>,
    named: &Named,
    now: OffsetDateTime,
) -> Result<PrincipalId> {
    if crate::mail_domains::is_own_domain(tx, named.address.domain()).await? {
        return Err(StoreError::MailRefused(format!(
            "mail from outside may not come from {}, which is on one of the org's own domains",
            named.address
        )));
    }
    let found: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM external_contacts WHERE address = $1")
            .bind(named.address.as_str())
            .fetch_optional(&mut **tx)
            .await?;
    if let Some(id) = found {
        if made_by.is_none() {
            // Mail from an address shows it is there: bounces before no longer count
            // (decision 0099).
            sqlx::query(
                "UPDATE external_contacts SET hard_bounces = 0, undeliverable_until = NULL \
                 WHERE id = $1 AND (hard_bounces > 0 OR undeliverable_until IS NOT NULL)",
            )
            .bind(id)
            .execute(&mut **tx)
            .await?;
        }
        return Ok(PrincipalId::from_uuid(id));
    }
    let id = PrincipalId::generate();
    let name = named
        .name
        .as_deref()
        .and_then(|n| crate::people::check_name(n).ok())
        .unwrap_or(named.address.as_str());
    sqlx::query(
        "INSERT INTO principals (id, org_id, kind, name, created_at, created_by) \
         VALUES ($1, $2, 'contact', $3, $4, $5)",
    )
    .bind(id.as_uuid())
    .bind(org.as_uuid())
    .bind(name)
    .bind(now)
    // A sender's contact is made by itself, arriving; one a message names, by its sender.
    .bind(made_by.unwrap_or(id).as_uuid())
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO external_contacts (org_id, id, address, created_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(org.as_uuid())
    .bind(id.as_uuid())
    .bind(named.address.as_str())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    audit::append(
        tx,
        audit::Record {
            org,
            actor: None,
            action: "contact_created",
            object: None,
            details: json!({ "contact": id, "from_mail": true }),
            event_seq: None,
        },
    )
    .await?;
    Ok(id)
}

/// Who to tell of mail to a mailbox: its person, or its linked group.
fn told_of(mailbox: &Object) -> Option<PrincipalId> {
    ["user", "group"].into_iter().find_map(|field| {
        mailbox
            .body
            .get(field)
            .and_then(Value::as_str)
            .and_then(|p| p.parse().ok())
    })
}

/// A mailbox mail reaches: its audience, which the item is addressed to, and who to tell.
struct Reached {
    audience: PrincipalId,
    told: Option<PrincipalId>,
    /// The mailbox and its ticket key, if support is on in it (decision 0103).
    support: Option<(ObjectId, String)>,
}

/// The mailbox and its ticket key, if support is on in it.
fn support_of(mailbox: &Object) -> Option<(ObjectId, String)> {
    if mailbox.body.get("support") != Some(&Value::Bool(true)) {
        return None;
    }
    let key = mailbox.body.get("ticket_key").and_then(Value::as_str)?;
    Some((mailbox.id, key.to_owned()))
}

impl Write {
    /// The item's `to`, `cc` and `bcc`: the org's own addresses become their mailboxes'
    /// audiences, and outside ones contacts. An own address with no mailbox was nobody's, and
    /// is left out. Each envelope recipient the headers do not name is a hidden one.
    async fn addressing(
        &mut self,
        sender: PrincipalId,
        mail: &ReceivedMail,
        reached: &mut Vec<Reached>,
    ) -> Result<[Vec<PrincipalId>; 3]> {
        let org = self.ctx.org();
        let mut addressing: [Vec<PrincipalId>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut seen = BTreeSet::from([sender]);
        for (i, list) in [&mail.to, &mail.cc].into_iter().enumerate() {
            for named in list {
                let principal =
                    if crate::mail_domains::is_own_domain(&mut self.tx, named.address.domain())
                        .await?
                    {
                        match self
                            .reach(named.address.local(), named.address.domain(), reached)
                            .await?
                        {
                            Some(audience) => audience,
                            None => continue,
                        }
                    } else {
                        contact_for(&mut self.tx, org, Some(sender), named, self.now).await?
                    };
                if seen.insert(principal) {
                    addressing[i].push(principal);
                }
            }
        }
        for address in &mail.recipients {
            let audience = self
                .reach(address.local(), address.domain(), reached)
                .await?
                .ok_or_else(|| {
                    StoreError::MailRefused(format!("no mailbox has the address {address}"))
                })?;
            if seen.insert(audience) {
                addressing[2].push(audience);
            }
        }
        Ok(addressing)
    }

    /// Where the sender asks for answers to go, as the item keeps it: each `Reply-To` address
    /// once, with its name. They are kept as written, not as contacts: nothing checks that
    /// the sender may speak for them, and a reply makes the contact when it is sent. An
    /// address on one of the org's own domains is left out, since nobody outside says where
    /// the org's mail goes, and so is the sender's own, which says nothing new.
    async fn answer_to(&mut self, mail: &ReceivedMail) -> Result<Vec<Value>> {
        let mut seen = BTreeSet::from([mail.from.address.as_str().to_owned()]);
        let mut answer_to = Vec::new();
        for named in &mail.reply_to {
            if crate::mail_domains::is_own_domain(&mut self.tx, named.address.domain()).await?
                || !seen.insert(named.address.as_str().to_owned())
            {
                continue;
            }
            let name = named
                .name
                .as_deref()
                .and_then(|n| crate::people::check_name(n).ok());
            answer_to.push(match name {
                Some(name) => json!({ "address": named.address.as_str(), "name": name }),
                None => json!({ "address": named.address.as_str() }),
            });
        }
        Ok(answer_to)
    }

    async fn receive_mail(&mut self, sender: PrincipalId, mail: ReceivedMail) -> Result<Received> {
        let org = self.ctx.org();
        // Sent again, because the sender's server never heard it arrived: the item it made.
        if let Some(item) = self
            .received_before(sender, mail.message_id.as_deref())
            .await?
        {
            let duplicates = std::iter::once(&mail.original)
                .chain(&mail.html)
                .chain(&mail.attachments)
                .map(|f| f.blob.id)
                .collect();
            tracing::info!(org = %org, item = %item.id, "mail received again");
            return Ok(Received { item, duplicates });
        }
        let mut reached: Vec<Reached> = Vec::new();
        let addressing = self.addressing(sender, &mail, &mut reached).await?;

        // Files: each new, the org's copy of the same content used if it has one.
        let attachments_container = self.fixed_container_as_platform(Fixed::Attachments).await?;
        let mut duplicates = Vec::new();
        let mut make = async |this: &mut Self, file: &ReceivedFile| -> Result<ObjectId> {
            let (id, duplicate) = this
                .received_file(&attachments_container, sender, file)
                .await?;
            if let Some(blob) = duplicate {
                duplicates.push(blob);
            }
            Ok(id)
        };
        let original = make(self, &mail.original).await?;
        let html = match &mail.html {
            Some(file) => Some(make(self, file).await?),
            None => None,
        };
        let mut attachments = Vec::with_capacity(mail.attachments.len());
        for file in &mail.attachments {
            attachments.push(make(self, file).await?);
        }

        // The conversation it joins, if it answers an item the org holds.
        let answered = self.answered(&mail.answers).await?;
        let answer_to = self.answer_to(&mail).await?;

        let mut body = Map::new();
        body.insert("subject".into(), json!(mail.subject));
        body.insert("body".into(), mail.body);
        body.insert("from".into(), json!(sender));
        for (field, list) in ["to", "cc", "bcc"].into_iter().zip(&addressing) {
            if !list.is_empty() {
                body.insert(field.into(), json!(list));
            }
        }
        if !attachments.is_empty() {
            body.insert("attachments".into(), json!(attachments));
        }
        if let Some((reply_to, conversation)) = answered {
            body.insert("reply_to".into(), json!(reply_to));
            body.insert("conversation".into(), json!(conversation));
        }
        body.insert("external".into(), json!(true));
        if !answer_to.is_empty() {
            body.insert("answer_to".into(), json!(answer_to));
        }
        if let Some(id) = &mail.message_id {
            body.insert("message_id".into(), json!(id));
        }
        if let Some(html) = html {
            body.insert("html".into(), json!(html));
        }
        body.insert("original".into(), json!(original));
        if !mail.remote_images.is_empty() {
            body.insert("remote_images".into(), json!(mail.remote_images));
        }
        body.insert("checks".into(), json!(mail.checks));
        if let Some(quarantine) = mail.quarantine {
            body.insert("quarantine".into(), json!(quarantine.as_str()));
        }
        if mail.more_attachments > 0 {
            body.insert("more_attachments".into(), json!(mail.more_attachments));
        }
        if mail.automatic {
            body.insert("automatic".into(), json!(true));
        }

        let container = self.fixed_container_as_platform(Fixed::Mail).await?;
        let item = self
            .received_item(&container, sender, Value::Object(body))
            .await?;

        if let Some(quarantine) = mail.quarantine {
            jobs::enqueue(
                &mut self.tx,
                Some(org),
                &JobKind::ExpireQuarantine(item.id),
                self.now + time::Duration::days(QUARANTINE_DAYS),
            )
            .await?;
            tracing::info!(org = %org, item = %item.id, reason = quarantine.as_str(), "mail quarantined");
        } else {
            self.deliver_received(&item, &reached).await?;
        }
        Ok(Received { item, duplicates })
    }

    /// Deletes a quarantined item one of its mailbox's people discarded: trashed at once, as
    /// if nobody had released it in time (decision 0100).
    pub(crate) async fn discard_held(&mut self, item: &Object) -> Result<()> {
        let released: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM annotations WHERE object_id = $1 AND kind = $2)",
        )
        .bind(item.id.as_uuid())
        .bind(builtin::mail_released().as_str())
        .fetch_one(&mut *self.tx)
        .await?;
        if released {
            return Err(StoreError::AnnotationRefused(
                "this mail was released, so it is deleted as other mail is".into(),
            ));
        }
        let org = self.ctx.org();
        trash_held(
            &mut self.tx,
            &self.registry,
            org,
            item.id,
            item.created_by,
            self.now,
            "discarded",
        )
        .await
    }

    /// Delivers a quarantined item someone released: to the mailboxes it is addressed to, as
    /// if it had just arrived (decision 0098).
    pub(crate) async fn deliver_released(&mut self, item: &Object) -> Result<()> {
        let audiences: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT g.principal_id FROM grants g \
             JOIN principals p ON p.id = g.principal_id AND p.mailbox IS NOT NULL \
             WHERE g.object_id = $1 AND g.field IN ('to', 'cc', 'bcc') ORDER BY g.principal_id",
        )
        .bind(item.id.as_uuid())
        .fetch_all(&mut *self.tx)
        .await?;
        let mut reached = Vec::new();
        for audience in audiences {
            let mailbox: Uuid = sqlx::query_scalar("SELECT mailbox FROM principals WHERE id = $1")
                .bind(audience)
                .fetch_one(&mut *self.tx)
                .await?;
            let object = fetch(&mut self.tx, ObjectId::from_uuid(mailbox)).await?;
            reached.push(Reached {
                audience: PrincipalId::from_uuid(audience),
                told: told_of(&object),
                support: support_of(&object),
            });
        }
        self.deliver_received(item, &reached).await
    }

    /// Delivers an item from outside: tells each mailbox's people, and marks it for those
    /// who asked Mail to act for them. Done on arrival, or when it is released.
    async fn deliver_received(&mut self, item: &Object, reached: &[Reached]) -> Result<()> {
        let told: Vec<PrincipalId> = reached
            .iter()
            .filter_map(|r| r.told)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.notify(item, &told, &Trigger::Message(Reason::Mail))
            .await?;
        self.mail_delivery(item).await?;
        // Mail sent by itself, such as an out-of-office reply, neither opens nor reopens one.
        if item.body.get("automatic") != Some(&Value::Bool(true)) {
            for (mailbox, key) in reached.iter().filter_map(|r| r.support.as_ref()) {
                self.ticket_on_arrival(item, *mailbox, key).await?;
            }
        }
        Ok(())
    }

    /// A customer's mail reached a support mailbox (decision 0103): a conversation without a
    /// ticket there gets one, `new`, numbered after the mailbox's last; a ticket waiting on the
    /// customer, or solved, is open again.
    async fn ticket_on_arrival(
        &mut self,
        item: &Object,
        mailbox: ObjectId,
        ticket_key: &str,
    ) -> Result<()> {
        // The conversation's first item holds it; if that is gone, this one starts it again.
        let first = item
            .body
            .get("conversation")
            .and_then(Value::as_str)
            .and_then(|id| id.parse().ok());
        let root = match first {
            Some(id) => match fetch(&mut self.tx, id).await {
                Ok(found) => found,
                Err(StoreError::NotFound(_)) => item.clone(),
                Err(e) => return Err(e),
            },
            None => item.clone(),
        };
        let key = mailbox.to_string();
        let kind = crate::annotations::kind_of(&self.registry, &builtin::mail_ticket())?;
        // One arrival at a time numbers the mailbox's tickets.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("ticket:{key}"))
            .execute(&mut *self.tx)
            .await?;
        let before: Option<Value> = sqlx::query_scalar(
            "SELECT value FROM annotations WHERE object_id = $1 AND kind = $2 AND key = $3 AND shared",
        )
        .bind(root.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(&key)
        .fetch_optional(&mut *self.tx)
        .await?;
        let at = crate::mail::rfc3339(self.now)?;
        let value = match before.clone() {
            None => {
                let last: Option<i64> = sqlx::query_scalar(
                    "SELECT max((value->>'number')::bigint) FROM annotations WHERE kind = $1 AND key = $2 AND shared",
                )
                .bind(kind.name.as_str())
                .bind(&key)
                .fetch_one(&mut *self.tx)
                .await?;
                json!({
                    "key": ticket_key,
                    "number": last.unwrap_or(0) + 1,
                    "status": "new",
                    "priority": "normal",
                    "at": at,
                })
            }
            Some(mut ticket) => {
                if !matches!(
                    ticket.get("status").and_then(Value::as_str),
                    Some("waiting" | "solved")
                ) {
                    return Ok(());
                }
                ticket["status"] = json!("open");
                ticket["at"] = json!(at);
                ticket
            }
        };
        let (value, _) = kind.check_value(&value)?;
        let row = sqlx::query(
            "INSERT INTO annotations AS a (org_id, id, object_id, kind, holder, key, shared, value, version, set_at, set_by) \
             VALUES ($1, $2, $3, $4, NULL, $5, true, $6, 1, $7, $8) \
             ON CONFLICT ON CONSTRAINT annotations_identity DO UPDATE \
             SET value = EXCLUDED.value, version = a.version + 1, set_at = EXCLUDED.set_at \
             RETURNING id",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(AnnotationId::generate().as_uuid())
        .bind(root.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(&key)
        .bind(&value)
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .fetch_one(&mut *self.tx)
        .await?;
        let id = AnnotationId::from_uuid(row.try_get("id")?);
        tracing::info!(org = %self.ctx.org(), item = %item.id, status = %value["status"], "ticket on arrival");
        self.record_annotation(
            Change {
                kind: "annotation_set",
                object: Some(&root),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "annotation": id, "kind": kind.name, "status": value["status"] }),
            },
            AnnotationTag {
                id,
                private_to: None,
                holder: None,
            },
        )
        .await?;
        // A ticket opened again opens on the issues it reports too (decision 0106).
        self.follow_reports(&root, &key, before.as_ref(), Some(&value))
            .await?;
        Ok(())
    }

    /// The item `sender` sent with `message_id` before, if any.
    async fn received_before(
        &mut self,
        sender: PrincipalId,
        message_id: Option<&str>,
    ) -> Result<Option<Object>> {
        let Some(message_id) = message_id else {
            return Ok(None);
        };
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT o.id FROM object_fields f JOIN objects o ON o.id = f.object_id AND o.org_id = f.org_id \
             WHERE f.org_id = $1 AND f.field = 'message_id' AND f.text_value = $2 \
             AND o.type_name = $3 AND o.created_by = $4 LIMIT 1",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(message_id)
        .bind(builtin::mail_item().as_str())
        .bind(sender.as_uuid())
        .fetch_optional(&mut *self.tx)
        .await?;
        match found {
            Some(id) => Ok(Some(fetch(&mut self.tx, ObjectId::from_uuid(id)).await?)),
            None => Ok(None),
        }
    }

    /// The audience of the org's mailbox at `local@domain`, noting it as reached; `None` if no
    /// mailbox has the address.
    async fn reach(
        &mut self,
        local: &str,
        domain: &str,
        reached: &mut Vec<Reached>,
    ) -> Result<Option<PrincipalId>> {
        let Some(mailbox) = mailbox_at(&mut self.tx, local, domain).await? else {
            return Ok(None);
        };
        if !reached.iter().any(|r| r.audience == mailbox.audience) {
            let object = fetch(&mut self.tx, mailbox.id).await?;
            reached.push(Reached {
                audience: mailbox.audience,
                told: told_of(&object),
                support: support_of(&object),
            });
        }
        Ok(Some(mailbox.audience))
    }

    /// The item an answer replies to, and its conversation: the first of `answers` naming a
    /// live mail item of the org by its `Message-ID`.
    async fn answered(&mut self, answers: &[String]) -> Result<Option<(ObjectId, ObjectId)>> {
        for id in answers {
            // One the org sent outside is its item's id at one of its domains (decision 0099).
            if let Some((local, domain)) = id.rsplit_once('@')
                && let Ok(item) = Uuid::parse_str(local)
                && crate::mail_domains::is_own_domain(&mut self.tx, &domain.to_ascii_lowercase())
                    .await?
            {
                let row = sqlx::query(
                    "SELECT o.id, c.ref_value AS conversation FROM objects o \
                     LEFT JOIN object_fields c ON c.object_id = o.id AND c.org_id = o.org_id AND c.field = 'conversation' \
                     WHERE o.org_id = $1 AND o.id = $2 AND o.type_name = $3 AND o.state = 'live'",
                )
                .bind(self.ctx.org().as_uuid())
                .bind(item)
                .bind(builtin::mail_item().as_str())
                .fetch_optional(&mut *self.tx)
                .await?;
                if let Some(row) = row {
                    let item = ObjectId::from_uuid(row.try_get("id")?);
                    let conversation = row
                        .try_get::<Option<Uuid>, _>("conversation")?
                        .map_or(item, ObjectId::from_uuid);
                    return Ok(Some((item, conversation)));
                }
                continue;
            }
            let row = sqlx::query(
                "SELECT o.id, c.ref_value AS conversation FROM object_fields f \
                 JOIN objects o ON o.id = f.object_id AND o.org_id = f.org_id \
                 LEFT JOIN object_fields c ON c.object_id = o.id AND c.org_id = o.org_id AND c.field = 'conversation' \
                 WHERE f.org_id = $1 AND f.field = 'message_id' AND f.text_value = $2 \
                 AND o.type_name = $3 AND o.state = 'live' ORDER BY o.created_at LIMIT 1",
            )
            .bind(self.ctx.org().as_uuid())
            .bind(id)
            .bind(builtin::mail_item().as_str())
            .fetch_optional(&mut *self.tx)
            .await?;
            if let Some(row) = row {
                let item = ObjectId::from_uuid(row.try_get("id")?);
                let conversation = row
                    .try_get::<Option<Uuid>, _>("conversation")?
                    .map_or(item, ObjectId::from_uuid);
                return Ok(Some((item, conversation)));
            }
        }
        Ok(None)
    }

    /// A new file in the Attachments container, owned by the sender, holding `file`'s blob or
    /// the org's copy of the same content. Returns the file, and the blob not used, if any.
    async fn received_file(
        &mut self,
        container: &Object,
        sender: PrincipalId,
        file: &ReceivedFile,
    ) -> Result<(ObjectId, Option<Uuid>)> {
        let blob =
            crate::files::record_blob(&mut self.tx, self.ctx.org(), &file.blob, self.now).await?;
        let decl = self
            .registry
            .latest(&builtin::file())
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(builtin::file().to_string()))?;
        let body = json!({
            "name": file.name,
            "media_type": file.media_type,
            "size": file.blob.size,
            "sha256": crate::files::hex(&file.blob.sha256),
            "file_version": 1,
        });
        let object = self
            .platform_object(container, sender, &decl, body, true)
            .await?;
        sqlx::query(
            "INSERT INTO file_versions (org_id, file_id, version, blob_id, name, media_type, created_by, created_at) \
             VALUES ($1, $2, 1, $3, $4, $5, $6, $7)",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(object.id.as_uuid())
        .bind(blob)
        .bind(&file.name)
        .bind(&file.media_type)
        .bind(sender.as_uuid())
        .bind(self.now)
        .execute(&mut *self.tx)
        .await?;
        // Outside mail's attachments get previews as uploads do: they are opened in the
        // converter's sandbox, never here (decision 0110).
        if scribant_model::preview::worked_on(&file.media_type, file.blob.size) {
            jobs::enqueue(
                &mut self.tx,
                Some(self.ctx.org()),
                &JobKind::Thumbnail {
                    file: object.id,
                    version: 1,
                },
                self.now,
            )
            .await?;
        }
        Ok((object.id, (blob != file.blob.id).then_some(file.blob.id)))
    }

    /// The item, written by the platform, its files attached and its addressing granted.
    async fn received_item(
        &mut self,
        container: &Object,
        sender: PrincipalId,
        body: Value,
    ) -> Result<Object> {
        let decl = self
            .registry
            .latest(&builtin::mail_item())
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(builtin::mail_item().to_string()))?;
        let object = self
            .platform_object(container, sender, &decl, body, false)
            .await?;
        let valid = validate_body(&decl, &object.body)?;
        for file in crate::attachments::body_files(&valid.references) {
            self.attach_as_platform(&object, file).await?;
        }
        Ok(object)
    }

    /// An object the platform writes for `sender`: validated, its field grants given without a
    /// granter's check, its history and event recorded. A file stops inheriting, as the
    /// Attachments container's files do; an item inherits the Mail container's nothing.
    async fn platform_object(
        &mut self,
        parent: &Object,
        sender: PrincipalId,
        decl: &scribant_model::TypeDecl,
        body: Value,
        is_file: bool,
    ) -> Result<Object> {
        let parent_decl = decl_of(&self.registry, &parent.type_ref)?;
        if !scribant_model::TypeRegistry::can_contain(&parent_decl, decl) {
            return Err(StoreError::ParentRefused {
                parent: parent.type_ref.clone(),
                child: decl.type_ref.name.clone(),
            });
        }
        let valid = validate_body(decl, &body)?;
        let rows =
            field_grants::split(&mut self.tx, field_grants::rows_of(decl, &valid.body)?).await?;
        let id = ObjectId::generate();
        let mut path = parent.path.clone();
        path.push(parent.id);
        let object = Object {
            id,
            org: self.ctx.org(),
            type_ref: decl.type_ref.clone(),
            parent: Some(parent.id),
            path,
            version: 1,
            created_at: self.now,
            created_by: sender,
            modified_at: self.now,
            modified_by: sender,
            owner: sender,
            inherits: !is_file,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: scribant_model::State::Live,
            trash: None,
            lifecycle_state: decl.lifecycle.as_ref().map(|l| l.initial.clone()),
            legal_hold: false,
            body: field_grants::stored_body(decl, &valid.body),
        };
        let acl_root = if object.inherits {
            crate::access::acl_root_of(&mut self.tx, parent.id).await?
        } else {
            id
        };
        objects::insert(&mut self.tx, &object, acl_root).await?;
        objects::write_fields(&mut self.tx, decl, &object).await?;
        let changed = field_grants::write(
            &mut self.tx,
            &self.ctx,
            self.now,
            &object,
            &field_grants::Split::default(),
            &rows,
        )
        .await?;
        record_history(
            &mut self.tx,
            decl,
            &object,
            "create",
            json!({ "body": { "new": object.body } }),
        )
        .await?;
        let mut details = json!({ "type": object.type_ref, "parent": parent.id, "external": true });
        changed.record(&mut details);
        self.object_change_granting("create", &object, &changed, Vec::new(), details)
            .await?;
        Ok(object)
    }
}
