//! Mail going out to the internet (spec 6.8, decision 0099).
//!
//! When a mail item names an external contact, the store checks, in the item's own write, that
//! the writer holds `mail.send_external` on the sending mailbox and that the mailbox has an
//! external address, and queues [`JobKind::SendMail`]. The server runs the job: it reads what to
//! send with [`Store::outgoing_mail`], sends it, and records each recipient's outcome with
//! [`Store::record_outgoing`], as `coldline.mail.outgoing` annotations the platform alone
//! writes. Bounces are recorded with [`Store::record_bounce`].
//!
//! Like receiving, these act for the instance: they take an org and no actor.

use std::collections::{BTreeMap, BTreeSet};

use scribant_authz::{Action, Subject};
use scribant_model::{
    AnnotationId, EmailAddress, Namespace, Object, ObjectId, PrincipalId, builtin,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::{Authz, load_catalog};
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::jobs::{self, JobKind};
use crate::journal::{AnnotationTag, Change, Reach};
use crate::objects::{decl_of, fetch};
use crate::received::Named;
use crate::write::Write;

/// Hard bounces in a row after which an address is undeliverable (decision 0099).
pub const BOUNCES_TO_STOP: i32 = 3;

/// How long an address stays undeliverable, unless mail comes from it first.
pub const UNDELIVERABLE_DAYS: i64 = 30;

/// How many items up a reply's `References` reach.
const MAX_REFERENCES: usize = 20;

/// An outside recipient of an item, and how its delivery stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingRecipient {
    /// Its contact.
    pub contact: PrincipalId,
    /// Its address.
    pub address: EmailAddress,
    /// How many attempts were made for it so far.
    pub attempts: u32,
    /// Whether it is done: sent, or failed for good.
    pub done: bool,
    /// Whether it failed for good: a bounce or a relay's report of it again changes nothing.
    pub failed: bool,
    /// Whether the address is undeliverable now, after repeated hard bounces.
    pub undeliverable: bool,
}

/// What a mail item to send outside holds, ready to compose (decision 0099).
#[derive(Debug, Clone)]
pub struct OutgoingMail {
    /// The item.
    pub item: ObjectId,
    /// The sending mailbox's name and external address.
    pub from: Named,
    /// `To`: its contacts, and its internal recipients with an external address.
    pub to: Vec<Named>,
    /// `Cc`, likewise.
    pub cc: Vec<Named>,
    /// Every outside recipient, Bcc's among them, in the order they are named.
    pub recipients: Vec<OutgoingRecipient>,
    /// The subject.
    pub subject: String,
    /// The body, if it has one.
    pub body: Option<Value>,
    /// When it was sent.
    pub sent_at: OffsetDateTime,
    /// Its `Message-ID`, without angle brackets.
    pub message_id: String,
    /// The `Message-ID` of the item it answers.
    pub in_reply_to: Option<String>,
    /// The conversation's ids, oldest first.
    pub references: Vec<String>,
    /// Why Mail sent it by itself: `away` or `forwarded`.
    pub auto: Option<String>,
    /// Its attachments' files.
    pub attachments: Vec<ObjectId>,
    /// The files its body shows as images.
    pub images: Vec<ObjectId>,
}

/// How a recipient's delivery ended this time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutgoingStatus {
    /// Taken by the server it was sent to.
    Sent,
    /// Not yet: tried again later.
    Waiting,
    /// Failed for good; `hard` if the address itself was refused (`5.x.x`), which counts
    /// toward making it undeliverable.
    Failed {
        /// Whether the address was refused for good.
        hard: bool,
    },
}

/// One recipient's outcome, to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    /// The recipient's contact.
    pub contact: PrincipalId,
    /// How it ended.
    pub status: OutgoingStatus,
    /// The server's reply, or why it was not sent, cut to 1,000 characters.
    pub reply: Option<String>,
}

/// A bounce recorded: what a report of it needs, to join the item's conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bounced {
    /// The sending mailbox's external address, at which the report is kept.
    pub mailbox: EmailAddress,
    /// The item's `Message-ID`, which the report answers.
    pub message_id: String,
    /// The item's subject.
    pub subject: String,
    /// Whether the report names a recipient that had not failed before, so it is news.
    pub news: bool,
}

/// The `Message-ID` of an item Scribant sends: its id at the sending domain.
#[must_use]
pub fn message_id_of(item: ObjectId, domain: &str) -> String {
    format!("{item}@{domain}")
}

/// The envelope sender of an item Scribant sends, at which its bounces arrive (VERP).
#[must_use]
pub fn bounce_address(item: ObjectId, domain: &str) -> String {
    format!("bounce+{item}@{domain}")
}

/// The item a bounce address names, if `local` is one: `bounce+<id>`.
#[must_use]
pub fn bounced_item(local: &str) -> Option<ObjectId> {
    let id = local.strip_prefix("bounce+")?;
    Uuid::parse_str(id).ok().map(ObjectId::from_uuid)
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

impl Store {
    /// What to send of `item`, for the mail sender, or `None` if there is nothing to send: it
    /// is gone, names no contact, or its mailbox no longer has an external address.
    ///
    /// # Errors
    /// If the database fails, or a stored address does not read.
    #[tracing::instrument(skip(self), fields(org = %org))]
    pub async fn outgoing_mail(
        &self,
        org: scribant_model::OrgId,
        item: ObjectId,
    ) -> Result<Option<OutgoingMail>> {
        let mut tx = self.begin(org).await?;
        let found = outgoing(&mut tx, item, self.now()).await;
        tx.commit().await?;
        found
    }

    /// Records each recipient's outcome on `item` as its `coldline.mail.outgoing` annotation,
    /// counts hard failures against their contacts, clears the count of those sent, and queues
    /// attempt `next` at its time if there is one.
    ///
    /// # Errors
    /// If the item is gone, or the database fails.
    #[tracing::instrument(skip(self, outcomes), fields(org = %org))]
    pub async fn record_outgoing(
        &self,
        org: scribant_model::OrgId,
        item: ObjectId,
        attempt: u32,
        outcomes: &[Delivered],
        next: Option<(u32, OffsetDateTime)>,
    ) -> Result<()> {
        let mut write = self.platform_write(org, item).await?;
        let object = fetch(&mut write.tx, item).await?;
        for outcome in outcomes {
            let retry = next
                .filter(|_| outcome.status == OutgoingStatus::Waiting)
                .map(|(_, at)| at);
            write
                .record_delivery(&object, attempt, outcome, retry)
                .await?;
        }
        if let Some((attempt, at)) = next {
            jobs::enqueue(
                &mut write.tx,
                Some(org),
                &JobKind::SendMail { item, attempt },
                at,
            )
            .await?;
        }
        write.commit().await
    }

    /// Records a bounce of `item` for the recipients at `failed` (decision 0099): each that
    /// is a recipient of it and not yet failed is marked failed, with the report's words, and
    /// a hard failure counts against its contact. Returns what a report needs to join the
    /// conversation, if the item is one of the org's sent outside.
    ///
    /// # Errors
    /// If the database fails.
    #[tracing::instrument(skip(self, failed), fields(org = %org))]
    pub async fn record_bounce(
        &self,
        org: scribant_model::OrgId,
        item: ObjectId,
        failed: &[(EmailAddress, bool, String)],
    ) -> Result<Option<Bounced>> {
        let mut tx = self.begin(org).await?;
        let Some(mail) = outgoing(&mut tx, item, self.now()).await? else {
            tx.commit().await?;
            return Ok(None);
        };
        tx.commit().await?;
        let outcomes: Vec<Delivered> = failed
            .iter()
            .filter_map(|(address, hard, words)| {
                let recipient = mail
                    .recipients
                    .iter()
                    .find(|r| r.address == *address && !r.failed)?;
                Some(Delivered {
                    contact: recipient.contact,
                    status: OutgoingStatus::Failed { hard: *hard },
                    reply: Some(cut(words, 1000)),
                })
            })
            .collect();
        if !outcomes.is_empty() {
            let attempts = mail
                .recipients
                .iter()
                .map(|r| r.attempts)
                .max()
                .unwrap_or(0);
            self.record_outgoing(org, item, attempts.saturating_sub(1), &outcomes, None)
                .await?;
        }
        let from = EmailAddress::parse(mail.from.address.as_str())
            .map_err(|e| StoreError::Corrupt(format!("a mailbox's address: {e}")))?;
        Ok(Some(Bounced {
            mailbox: from,
            message_id: mail.message_id,
            subject: mail.subject,
            news: !outcomes.is_empty(),
        }))
    }

    /// The current content of `file`, for sending `item` outside: only if `item` names it, as
    /// an attachment or an image in its body.
    ///
    /// # Errors
    /// If the database fails.
    #[tracing::instrument(skip(self), fields(org = %org))]
    pub async fn outgoing_file(
        &self,
        org: scribant_model::OrgId,
        item: ObjectId,
        file: ObjectId,
    ) -> Result<Option<crate::Content>> {
        let mut tx = self.begin(org).await?;
        let object = match fetch(&mut tx, item).await {
            Ok(object) => object,
            Err(StoreError::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut named = refs(&object, "attachments");
        if let Some(body) = object.body.get("body") {
            image_files(body, &mut named);
        }
        if object.type_ref.name != builtin::mail_item() || !named.contains(&file) {
            tx.commit().await?;
            return Ok(None);
        }
        let row = sqlx::query(
            "SELECT v.version, v.name, v.media_type, b.id AS blob_id, b.size AS blob_size, b.data_key, b.key_version, b.sha256 \
             FROM file_versions v JOIN blobs b ON b.id = v.blob_id \
             WHERE v.file_id = $1 ORDER BY v.version DESC LIMIT 1",
        )
        .bind(file.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(|row| {
            Ok(crate::Content {
                file,
                version: u32::try_from(row.try_get::<i32, _>("version")?)
                    .map_err(|_| StoreError::Corrupt("file version".into()))?,
                name: row.try_get("name")?,
                media_type: row.try_get("media_type")?,
                blob: crate::files::blob_row(&row)?,
            })
        })
        .transpose()
    }

    /// Clears `contact`'s run of hard bounces, so that mail to its address is tried again
    /// (decision 0099). Needs an Owner or Admin. Returns whether it was marked undeliverable.
    ///
    /// # Errors
    /// [`StoreError::Forbidden`] for anyone else; [`StoreError::UnknownPrincipal`] if it is not
    /// one of the org's contacts.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn clear_undeliverable(
        &self,
        ctx: &PermissionContext,
        contact: PrincipalId,
    ) -> Result<bool> {
        let (mut tx, now) = self
            .org_write(ctx, scribant_authz::OrgAction::ManageMail)
            .await?;
        let was: Option<Option<OffsetDateTime>> = sqlx::query_scalar(
            "SELECT undeliverable_until FROM external_contacts WHERE id = $1 FOR UPDATE",
        )
        .bind(contact.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(was) = was else {
            return Err(StoreError::UnknownPrincipal(contact));
        };
        sqlx::query(
            "UPDATE external_contacts SET hard_bounces = 0, undeliverable_until = NULL WHERE id = $1",
        )
        .bind(contact.as_uuid())
        .execute(&mut *tx)
        .await?;
        let marked = was.is_some_and(|until| until > now);
        crate::audit::append(
            &mut tx,
            crate::audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "contact_bounces_cleared",
                object: None,
                details: json!({ "contact": contact, "was_undeliverable": marked }),
                event_seq: None,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(marked)
    }

    /// The address mail from `mailbox` goes out from, if it has one (decision 0099): the one
    /// chosen for it, or else its oldest on a verified domain. For a member, as the directory shows addresses to all.
    ///
    /// # Errors
    /// If the actor is not an active member, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn outside_address(
        &self,
        ctx: &PermissionContext,
        mailbox: ObjectId,
    ) -> Result<Option<EmailAddress>> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let found = mailbox_address(&mut tx, mailbox, None).await;
        tx.commit().await?;
        Ok(found?.map(|named| named.address))
    }

    /// A write the platform makes on `item`'s behalf: as its writer, with nothing granted.
    async fn platform_write(&self, org: scribant_model::OrgId, item: ObjectId) -> Result<Write> {
        let (mut tx, now) = self.begin_write(org).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let writer = PrincipalId::from_uuid(
            sqlx::query_scalar::<_, Uuid>("SELECT created_by FROM objects WHERE id = $1")
                .bind(item.as_uuid())
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(StoreError::NotFound(item))?,
        );
        let mail_app: Namespace = builtin::MAIL_APP
            .parse()
            .map_err(|e| StoreError::Corrupt(format!("Mail's namespace: {e}")))?;
        let authz = Authz {
            catalog: load_catalog(&mut tx, &registry).await?,
            subject: Subject {
                user: writer,
                active: false,
                principals: BTreeSet::from([writer]),
                org_roles: BTreeSet::new(),
            },
            policy: scribant_authz::SpaceCreation::Admins,
            now,
            app: Some(mail_app.clone()),
            archived: std::sync::Arc::new(crate::access::archived_spaces(&mut tx).await?),
        };
        Ok(Write {
            tx,
            ctx: PermissionContext::for_app(org, writer, mail_app),
            now,
            registry,
            authz,
            seq: None,
            notified: BTreeSet::new(),
        })
    }
}

/// The contacts among `ids`.
async fn contacts_among(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[PrincipalId],
) -> Result<BTreeMap<PrincipalId, ContactRow>> {
    let uuids: Vec<Uuid> = ids.iter().map(PrincipalId::as_uuid).collect();
    let rows = sqlx::query(
        "SELECT c.id, c.address, p.name, c.undeliverable_until FROM external_contacts c \
         JOIN principals p ON p.id = c.id AND p.org_id = c.org_id WHERE c.id = ANY($1)",
    )
    .bind(&uuids)
    .fetch_all(&mut **tx)
    .await?;
    let mut out = BTreeMap::new();
    for row in rows {
        let id = PrincipalId::from_uuid(row.try_get("id")?);
        let address: String = row.try_get("address")?;
        let name: String = row.try_get("name")?;
        let address = EmailAddress::parse(&address)
            .map_err(|e| StoreError::Corrupt(format!("a contact's address: {e}")))?;
        out.insert(
            id,
            ContactRow {
                name: (name != address.as_str()).then_some(name),
                address,
                undeliverable_until: row.try_get("undeliverable_until")?,
            },
        );
    }
    Ok(out)
}

struct ContactRow {
    address: EmailAddress,
    name: Option<String>,
    undeliverable_until: Option<OffsetDateTime>,
}

/// The address `item` went out from, if it was sent outside and that is known.
async fn sent_from(
    tx: &mut Transaction<'_, Postgres>,
    item: ObjectId,
) -> Result<Option<EmailAddress>> {
    let address: Option<String> =
        sqlx::query_scalar("SELECT address FROM mail_sent_from WHERE item_id = $1")
            .bind(item.as_uuid())
            .fetch_optional(&mut **tx)
            .await?;
    address
        .map(|a| EmailAddress::parse(&a))
        .transpose()
        .map_err(|e| StoreError::Corrupt(format!("the address an item went out from: {e}")))
}

/// The external address `mailbox` sends from, on a verified domain, and its name: `written`,
/// while it is still the mailbox's; otherwise the one chosen for it, or else its oldest.
async fn mailbox_address(
    tx: &mut Transaction<'_, Postgres>,
    mailbox: ObjectId,
    written: Option<&EmailAddress>,
) -> Result<Option<Named>> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT a.local_part || '@' || d.name AS address FROM mail_addresses a \
         JOIN mail_domains d ON d.id = a.domain_id AND d.org_id = a.org_id \
         WHERE a.mailbox_id = $1 AND d.verified_at IS NOT NULL \
         ORDER BY (a.local_part = $2 AND d.name = $3) IS TRUE DESC, {} LIMIT 1",
        crate::mail_domains::SENDS_FIRST
    )))
    .bind(mailbox.as_uuid())
    .bind(written.map(EmailAddress::local))
    .bind(written.map(EmailAddress::domain))
    .fetch_optional(&mut **tx)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let address: String = row.try_get("address")?;
    let address = EmailAddress::parse(&address)
        .map_err(|e| StoreError::Corrupt(format!("a mailbox's address: {e}")))?;
    let object = fetch(tx, mailbox).await?;
    let name = match object.body.get("name").and_then(Value::as_str) {
        Some(name) => Some(name.to_owned()),
        None => match object.body.get("user").and_then(Value::as_str) {
            Some(user) => {
                let user = Uuid::parse_str(user)
                    .map_err(|_| StoreError::Corrupt("a mailbox's user".into()))?;
                sqlx::query_scalar::<_, String>("SELECT name FROM principals WHERE id = $1")
                    .bind(user)
                    .fetch_optional(&mut **tx)
                    .await?
            }
            None => None,
        },
    };
    Ok(Some(Named { address, name }))
}

fn principals(body: &Value, field: &str) -> Vec<PrincipalId> {
    let one = |v: &Value| {
        v.as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .map(PrincipalId::from_uuid)
    };
    match body.get(field) {
        Some(Value::Array(list)) => list.iter().filter_map(one).collect(),
        Some(v) => one(v).into_iter().collect(),
        None => Vec::new(),
    }
}

fn refs(object: &Object, field: &str) -> Vec<ObjectId> {
    match object.body.get(field) {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
            .map(ObjectId::from_uuid)
            .collect(),
        Some(Value::String(s)) => Uuid::parse_str(s)
            .ok()
            .map(ObjectId::from_uuid)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// The files `body`'s `image` nodes show.
fn image_files(body: &Value, out: &mut Vec<ObjectId>) {
    if body.get("type").and_then(Value::as_str) == Some("image")
        && let Some(file) = body
            .get("attrs")
            .and_then(|a| a.get("file"))
            .and_then(Value::as_str)
            .and_then(|f| Uuid::parse_str(f).ok())
            .map(ObjectId::from_uuid)
        && !out.contains(&file)
    {
        out.push(file);
    }
    if let Some(children) = body.get("content").and_then(Value::as_array) {
        for child in children {
            image_files(child, out);
        }
    }
}

/// The `Message-ID` an item is known by: its own, if it came from outside; otherwise the one
/// Scribant gives it at `domain`.
fn known_id(object: &Object, domain: &str) -> String {
    object
        .body
        .get("message_id")
        .and_then(Value::as_str)
        .map_or_else(|| message_id_of(object.id, domain), ToOwned::to_owned)
}

/// How `ids` are shown in a header: contacts, and internal recipients at their outside
/// address; others are left out.
async fn shown(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[PrincipalId],
    contacts: &BTreeMap<PrincipalId, ContactRow>,
) -> Result<Vec<Named>> {
    let mut out = Vec::new();
    for &id in ids {
        if let Some(contact) = contacts.get(&id) {
            out.push(Named {
                address: contact.address.clone(),
                name: contact.name.clone(),
            });
        } else if let Some(mailbox) = crate::mail::mailbox_of(tx, id).await?
            && let Some(named) = mailbox_address(tx, mailbox, None).await?
        {
            out.push(named);
        }
    }
    Ok(out)
}

/// Each outside recipient among `named`, once, and how it stands from its annotation.
async fn standing(
    tx: &mut Transaction<'_, Postgres>,
    item: ObjectId,
    named: &[PrincipalId],
    contacts: &BTreeMap<PrincipalId, ContactRow>,
    now: OffsetDateTime,
) -> Result<Vec<OutgoingRecipient>> {
    let rows = sqlx::query(
        "SELECT key, value FROM annotations WHERE object_id = $1 AND kind = $2 AND holder IS NULL",
    )
    .bind(item.as_uuid())
    .bind(builtin::mail_outgoing().as_str())
    .fetch_all(&mut **tx)
    .await?;
    let mut stood: BTreeMap<String, Value> = BTreeMap::new();
    for row in rows {
        stood.insert(row.try_get("key")?, row.try_get("value")?);
    }
    let mut recipients = Vec::new();
    let mut seen = BTreeSet::new();
    for &id in named {
        let Some(contact) = contacts.get(&id) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let value = stood.get(&id.to_string());
        let status = value.and_then(|v| v.get("status")).and_then(Value::as_str);
        recipients.push(OutgoingRecipient {
            contact: id,
            address: contact.address.clone(),
            attempts: value
                .and_then(|v| v.get("attempts"))
                .and_then(Value::as_u64)
                .and_then(|a| u32::try_from(a).ok())
                .unwrap_or(0),
            done: matches!(status, Some("sent" | "failed")),
            failed: status == Some("failed"),
            undeliverable: contact.undeliverable_until.is_some_and(|until| until > now),
        });
    }
    Ok(recipients)
}

/// What `object` answers, and the conversation above it, oldest first, by `Message-ID`.
async fn conversation(
    tx: &mut Transaction<'_, Postgres>,
    object: &Object,
    domain: &str,
) -> Result<(Option<String>, Vec<String>)> {
    let mut references = Vec::new();
    let mut up = refs(object, "reply_to").first().copied();
    while let Some(id) = up {
        if references.len() == MAX_REFERENCES {
            break;
        }
        let parent = match fetch(tx, id).await {
            Ok(parent) => parent,
            Err(StoreError::NotFound(_)) => break,
            Err(e) => return Err(e),
        };
        // At the domain it went out from, which is how those it was sent to know it.
        let sent = sent_from(tx, id).await?;
        references.push(known_id(
            &parent,
            sent.as_ref().map_or(domain, EmailAddress::domain),
        ));
        up = refs(&parent, "reply_to").first().copied();
    }
    let in_reply_to = references.first().cloned();
    references.reverse();
    Ok((in_reply_to, references))
}

async fn outgoing(
    tx: &mut Transaction<'_, Postgres>,
    item: ObjectId,
    now: OffsetDateTime,
) -> Result<Option<OutgoingMail>> {
    let object = match fetch(tx, item).await {
        Ok(object) => object,
        Err(StoreError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    if object.type_ref.name != builtin::mail_item()
        || object.body.get("external") == Some(&Value::Bool(true))
    {
        return Ok(None);
    }
    // Bcc is hidden, so kept apart from the stored body.
    let registry = Store::load_registry(tx).await?;
    let decl = decl_of(&registry, &object.type_ref)?;
    let whole = crate::field_grants::whole_body(tx, &object, &decl).await?;
    let (to, cc, bcc) = (
        principals(&whole, "to"),
        principals(&whole, "cc"),
        principals(&whole, "bcc"),
    );
    let named: Vec<PrincipalId> = to.iter().chain(&cc).chain(&bcc).copied().collect();
    let contacts = contacts_among(tx, &named).await?;
    if contacts.is_empty() {
        return Ok(None);
    }
    let Some(sender) = principals(&whole, "from").first().copied() else {
        return Ok(None);
    };
    let Some(mailbox) = crate::mail::mailbox_of(tx, sender).await? else {
        return Ok(None);
    };
    let written = sent_from(tx, item).await?;
    let Some(from) = mailbox_address(tx, mailbox, written.as_ref()).await? else {
        return Ok(None);
    };
    // Its `Message-ID` is the same at every attempt, whatever becomes of the address.
    let domain = written
        .as_ref()
        .unwrap_or(&from.address)
        .domain()
        .to_owned();

    let to_named = shown(tx, &to, &contacts).await?;
    let cc_named = shown(tx, &cc, &contacts).await?;
    let recipients = standing(tx, item, &named, &contacts, now).await?;
    let (in_reply_to, references) = conversation(tx, &object, &domain).await?;

    let mut images = Vec::new();
    if let Some(body) = object.body.get("body") {
        image_files(body, &mut images);
    }
    Ok(Some(OutgoingMail {
        item,
        message_id: message_id_of(item, &domain),
        from,
        to: to_named,
        cc: cc_named,
        recipients,
        subject: object
            .body
            .get("subject")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        body: object.body.get("body").cloned(),
        sent_at: object.created_at,
        in_reply_to,
        references,
        auto: object
            .body
            .get("auto")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        attachments: refs(&object, "attachments"),
        images,
    }))
}

impl Write {
    /// For a new mail item that names an external contact: checks the writer may send it
    /// outside from its mailbox, which has an external address, and queues it to be sent
    /// (decision 0099). Does nothing for mail from outside, or mail that stays inside.
    ///
    /// `body` is the item's whole body, its Bcc included.
    pub(crate) async fn send_outside(&mut self, item: &Object, body: &Value) -> Result<()> {
        if item.type_ref.name != builtin::mail_item()
            || item.body.get("external") == Some(&Value::Bool(true))
        {
            return Ok(());
        }
        let named: Vec<PrincipalId> = ["to", "cc", "bcc"]
            .iter()
            .flat_map(|f| principals(body, f))
            .collect();
        if contacts_among(&mut self.tx, &named).await?.is_empty() {
            return Ok(());
        }
        let refused = |why: &str| StoreError::MailRefused(why.to_owned());
        let sender = principals(body, "from")
            .first()
            .copied()
            .ok_or_else(|| refused("mail must come from a mailbox"))?;
        let mailbox = crate::mail::mailbox_of(&mut self.tx, sender)
            .await?
            .ok_or_else(|| refused("mail must come from a mailbox"))?;
        let mailbox = fetch(&mut self.tx, mailbox).await?;
        let decl = decl_of(&self.registry, &mailbox.type_ref)?;
        let verb = Action::Custom(
            builtin::SEND_EXTERNAL
                .parse()
                .map_err(|e| StoreError::Corrupt(format!("the verb's name: {e}")))?,
        );
        if !self
            .authz
            .access_on(&mut self.tx, &mailbox, &decl)
            .await?
            .allows(&verb)
        {
            return Err(StoreError::Forbidden {
                action: builtin::SEND_EXTERNAL.to_owned(),
                object: Some(mailbox.id),
            });
        }
        // The org's policy narrows who may send outside it (spec 10.2); it gives nobody the
        // verb.
        let policy: String = sqlx::query_scalar("SELECT external_mail FROM orgs WHERE id = $1")
            .bind(self.ctx.org().as_uuid())
            .fetch_one(&mut *self.tx)
            .await?;
        let policy = scribant_authz::ExternalMail::parse(&policy)
            .ok_or_else(|| StoreError::Corrupt(format!("external_mail {policy:?}")))?;
        if !scribant_authz::may_send_external(&self.authz.subject, policy) {
            return Err(StoreError::Forbidden {
                action: builtin::SEND_EXTERNAL.to_owned(),
                object: Some(mailbox.id),
            });
        }
        let from = mailbox_address(&mut self.tx, mailbox.id, None)
            .await?
            .ok_or_else(|| {
                refused(
                    "mail to outside addresses needs a mailbox with an external address on a verified domain",
                )
            })?;
        sqlx::query("INSERT INTO mail_sent_from (org_id, item_id, address) VALUES ($1, $2, $3)")
            .bind(self.ctx.org().as_uuid())
            .bind(item.id.as_uuid())
            .bind(from.address.as_str())
            .execute(&mut *self.tx)
            .await?;
        jobs::enqueue(
            &mut self.tx,
            Some(self.ctx.org()),
            &JobKind::SendMail {
                item: item.id,
                attempt: 0,
            },
            self.now,
        )
        .await
    }

    /// Records one recipient's outcome on `item`, and its contact's run of hard bounces.
    async fn record_delivery(
        &mut self,
        item: &Object,
        attempt: u32,
        outcome: &Delivered,
        next: Option<OffsetDateTime>,
    ) -> Result<()> {
        let kind = crate::annotations::kind_of(&self.registry, &builtin::mail_outgoing())?;
        let status = match outcome.status {
            OutgoingStatus::Sent => "sent",
            OutgoingStatus::Waiting => "waiting",
            OutgoingStatus::Failed { .. } => "failed",
        };
        let mut value = json!({
            "status": status,
            "at": crate::mail::rfc3339(self.now)?,
            "attempts": attempt + 1,
        });
        if let Some(reply) = &outcome.reply {
            value["reply"] = json!(cut(reply, 1000));
        }
        if let Some(next) = next {
            value["next"] = json!(crate::mail::rfc3339(next)?);
        }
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
        .bind(item.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(outcome.contact.to_string())
        .bind(&value)
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .fetch_one(&mut *self.tx)
        .await?;
        let id = AnnotationId::from_uuid(row.try_get("id")?);
        self.record_annotation(
            Change {
                kind: "annotation_set",
                object: Some(item),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "annotation": id, "kind": kind.name, "status": status }),
            },
            AnnotationTag {
                id,
                private_to: None,
                holder: None,
            },
        )
        .await?;
        match outcome.status {
            OutgoingStatus::Sent => {
                sqlx::query(
                    "UPDATE external_contacts SET hard_bounces = 0, undeliverable_until = NULL WHERE id = $1",
                )
                .bind(outcome.contact.as_uuid())
                .execute(&mut *self.tx)
                .await?;
            }
            OutgoingStatus::Failed { hard: true } => {
                sqlx::query(
                    "UPDATE external_contacts SET hard_bounces = hard_bounces + 1, \
                     undeliverable_until = CASE WHEN hard_bounces + 1 >= $2 \
                     THEN $3 ELSE undeliverable_until END WHERE id = $1",
                )
                .bind(outcome.contact.as_uuid())
                .bind(BOUNCES_TO_STOP)
                .bind(self.now + time::Duration::days(UNDELIVERABLE_DAYS))
                .execute(&mut *self.tx)
                .await?;
            }
            OutgoingStatus::Failed { hard: false } | OutgoingStatus::Waiting => {}
        }
        Ok(())
    }
}
