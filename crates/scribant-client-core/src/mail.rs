//! Mail's views and actions in the client (spec 8.3, 9.2, decision 0068).
//!
//! Every mail item is in the org's Mail container, and the client holds the newest the user
//! can view, by its window, with those it read back. A mailbox is an address: the directory
//! lists the org's mailboxes, and the groups the user is in say which are theirs (decision
//! 0065). These views sort the items into each of the user's mailboxes:
//!
//! - **Inbox:** addressed to the mailbox, or for the user's own, to a plain group they are in,
//!   and not filed. **Sent:** sent from it, and not filed.
//! - **Archive** and the user's **folders:** filed there in that mailbox. An item filed in a
//!   folder since deleted is in the Archive (decision 0066).
//! - **Starred** and the user's **labels:** marked so, among the mailbox's items.
//!
//! Mail from outside held in quarantine is in none of them until someone releases it
//! (decision 0098).
//!
//! A list groups items by conversation, newest first. The user's actions in the outbox that are
//! not final show as Mail will apply them: mail sent, a read mark, a star, a filing, a label, a
//! decision, a claim, a draft, a folder, and their settings (decision 0067). A refused send is
//! kept until the user discards it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use scribant_model::{Annotation, Object, ObjectId, PrincipalId, builtin, rich_text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::attachments::{AttachmentView, unresolved};
use crate::chat::{Pending, RefusedPost, pending_of, time_of};
use crate::client::parse_id;
use crate::error::{ClientError, Result};
use crate::mutation::Op;
use crate::outbox::{refusal, rfc3339};
use crate::reports::TicketIssue;
use crate::store::LocalStore;
use crate::view::{DirectoryView, MailboxView, Refusal};

/// The Mail app's id, as actions name it.
pub const APP: &str = builtin::MAIL_APP;

/// How many characters of an item's text a list shows.
const SNIPPET_CHARS: usize = 160;

/// Mail's kinds, by their names.
/// The kind of the user's mark that they have read an item.
pub(crate) const READ_KIND: &str = kinds::READ;

mod kinds {
    pub(super) const READ: &str = "coldline.mail.read";
    pub(super) const FLAG: &str = "coldline.mail.flag";
    pub(super) const FILED: &str = "coldline.mail.filed";
    pub(super) const LABELLED: &str = "coldline.mail.labelled";
    pub(super) const FOLDER: &str = "coldline.mail.folder";
    pub(super) const LABEL: &str = "coldline.mail.label";
    pub(super) const RECEIPT: &str = "coldline.mail.receipt";
    pub(super) const APPROVAL: &str = "coldline.mail.approval";
    pub(super) const CLAIM: &str = "coldline.mail.claim";
    pub(super) const RELEASED: &str = "coldline.mail.released";
    pub(super) const DRAFT: &str = "coldline.mail.draft";
    pub(super) const SIGNATURE: &str = "coldline.mail.signature";
    pub(super) const TEMPLATE: &str = "coldline.mail.template";
    pub(super) const RULE: &str = "coldline.mail.rule";
    pub(super) const AWAY: &str = "coldline.mail.away";
    pub(super) const FORWARDING: &str = "coldline.mail.forwarding";
    pub(super) const OUTGOING: &str = "coldline.mail.outgoing";
    pub(super) const IMAGES: &str = "coldline.mail.images";
    pub(super) const TICKET: &str = "coldline.mail.ticket";

    /// The kinds held on items that the views read.
    pub(super) const ON_ITEMS: [&str; 10] = [
        READ, FLAG, FILED, LABELLED, RECEIPT, APPROVAL, CLAIM, RELEASED, OUTGOING, TICKET,
    ];
    /// The user's own kinds on the Mail container.
    pub(super) const KEPT: [&str; 9] = [
        FOLDER, LABEL, DRAFT, SIGNATURE, TEMPLATE, RULE, AWAY, FORWARDING, IMAGES,
    ];
}

/// The folders every mailbox has, as filing names them.
const INBOX: &str = "inbox";
const ARCHIVE: &str = "archive";
/// What the user deleted, until they empty the Trash (decision 0080).
const TRASH: &str = "trash";
/// What the user deleted from the Trash: shown nowhere again.
const DELETED: &str = "deleted";

// -- What the UI sees -----------------------------------------------------------------------

/// One of the user's mailboxes, as Mail's navigation shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailboxEntry {
    /// The mailbox.
    pub id: String,
    /// Its audience: the principal mail to it is addressed to.
    pub audience: String,
    /// `personal` or `role`.
    pub kind: String,
    /// A personal mailbox's user.
    pub user: Option<String>,
    /// A role mailbox's address, without the `@`.
    pub address: Option<String>,
    /// A role mailbox's display name.
    pub name: Option<String>,
    /// Whether it is the user's own mailbox, rather than one they are a delegate for or a role
    /// mailbox's.
    pub own: bool,
    /// Items in its Inbox the user has not read.
    #[ts(type = "number")]
    pub unread: u64,
    /// For the user's own mailbox, its delegates; empty for any other (decision 0069).
    pub delegates: Vec<String>,
    /// For a support mailbox, the key its tickets are numbered after, such as `SUPPORT`;
    /// `None` while support is off (decision 0103).
    pub ticket_key: Option<String>,
}

/// One of the user's folders or labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailTag {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Whether the user's last change to it is not final yet.
    pub pending: bool,
}

/// Mail's navigation: the user's mailboxes, folders and labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailNavigation {
    /// The org's Mail container, once the client holds it: what reading back older mail
    /// reads.
    pub container: Option<String>,
    /// The user's own mailbox first, then those they are a delegate for, then role mailboxes
    /// by address. Their own is missing until it is made: opening Mail makes it.
    pub mailboxes: Vec<MailboxEntry>,
    /// Their folders, by name.
    pub folders: Vec<MailTag>,
    /// Their labels, by name.
    pub labels: Vec<MailTag>,
    /// Their drafts, scheduled ones among them.
    #[ts(type = "number")]
    pub drafts: u64,
    /// How much mail from outside is held in quarantine for their mailboxes (decision 0100).
    #[ts(type = "number")]
    pub quarantined: u64,
    /// Whether the client holds the Mail container back to its first item.
    pub at_start: bool,
}

/// Which of a mailbox's lists to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MailFolder {
    /// Addressed to it, and not filed.
    Inbox,
    /// Sent from it, and not filed.
    Sent,
    /// Filed in the Archive, or in a folder since deleted.
    Archive,
    /// Deleted by the user, until they empty the Trash (decision 0080).
    Trash,
    /// Starred by the user.
    Starred,
    /// Filed in one of the user's folders.
    Folder {
        /// The folder.
        id: String,
    },
    /// With one of the user's labels.
    Label {
        /// The label.
        id: String,
    },
}

/// A claim on an item in a role mailbox (decision 0066): the earliest stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailClaim {
    /// The role mailbox.
    pub mailbox: String,
    /// Who claimed it.
    pub by: String,
    /// Whether they marked it done.
    pub done: bool,
    /// Whether the user's change to it is not final yet.
    pub pending: bool,
}

/// A ticket: a customer's conversation in a support mailbox (decision 0103), held by the
/// conversation's first item. Its assignee is whoever holds the claim on that item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailTicket {
    /// The support mailbox.
    pub mailbox: String,
    /// The key its tickets are numbered after, such as `SUPPORT`.
    pub key: String,
    /// Its number in the mailbox: `SUPPORT-318` is 318.
    #[ts(type = "number")]
    pub number: u64,
    /// `new`, `open`, `waiting` (on the customer) or `solved`.
    pub status: String,
    /// `low`, `normal`, `high` or `urgent`.
    pub priority: String,
    /// When its status last changed.
    pub at: String,
    /// The issues it reports that the device holds (decision 0106).
    pub issues: Vec<TicketIssue>,
    /// Whether the user's change to it is not final yet.
    pub pending: bool,
}

/// One conversation in a mailbox's list. Outside Sent it is shown by the conversation's newest
/// item, wherever that is filed, as Mac mail shows a thread; in Sent, by its newest item there.
/// Its marks (unread, starred, labels, claim) are those of its items in the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts the list shows about a conversation, not one state"
)]
pub struct MailRow {
    /// The conversation: its first item's id.
    pub conversation: String,
    /// The item it is shown by.
    pub item: String,
    /// Every item of the conversation the device holds, oldest first: what the list's actions
    /// file, mark and delete, as the conversation's own actions do.
    pub items: Vec<String>,
    /// The conversation's newest item someone else wrote: what Mark as Unread marks, since
    /// what the user wrote is always read. `None` if they wrote it all.
    pub received: Option<String>,
    /// That item's sender: the audience of the mailbox it was sent from.
    pub from: String,
    /// Who wrote it.
    pub author: String,
    /// Who its newest item in this list is to, for the Sent list.
    pub to: Vec<String>,
    /// Its subject.
    pub subject: String,
    /// The start of its text.
    pub snippet: String,
    /// When it was sent.
    pub at: String,
    /// How many items the conversation has, as the device holds them; in Sent, how many of
    /// them are there.
    #[ts(type = "number")]
    pub count: u64,
    /// Whether any of them is unread.
    pub unread: bool,
    /// Whether any of them is starred.
    pub starred: bool,
    /// The newest item's importance, if not normal.
    pub importance: Option<String>,
    /// When a response is asked for by, if it is.
    pub respond_by: Option<String>,
    /// When a response from this list's mailbox is asked for by, while the conversation has
    /// none yet: "Waiting on me" (spec 8.3, decision 0069).
    pub waiting_on_me: Option<String>,
    /// When a response to mail this list's mailbox sent is asked for by, while nobody has
    /// answered: "Waiting on others" (spec 8.3, decision 0069).
    pub waiting_on_others: Option<String>,
    /// Whether an item asks the user to approve or decline it, and they have not.
    pub awaiting_decision: bool,
    /// The claim on it in this list's mailbox, if a role mailbox's; for a ticket, its
    /// assignee's.
    pub claim: Option<MailClaim>,
    /// Its ticket in this list's mailbox, if that is a support mailbox (decision 0103).
    pub ticket: Option<MailTicket>,
    /// The user's labels on its items.
    pub labels: Vec<String>,
    /// Whether any of its items attaches files.
    pub attached: bool,
    /// Whether it holds mail the user is sending that is not sent yet.
    pub pending: bool,
    /// The newest item, if Mail refused to send it.
    pub refused: Option<RefusedPost>,
    /// In the Quarantine, why the gateway held it: `spam`, `forged` or `failed`
    /// (decision 0098).
    pub held: Option<String>,
    /// Whether mail in it that went outside failed to reach someone (decision 0100).
    pub undelivered: bool,
    /// Whether any of its items came from outside, so the row is marked so whoever wrote the
    /// newest (decision 0101).
    pub outside: bool,
}

/// A mailbox's list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailList {
    /// Its conversations, newest first.
    pub rows: Vec<MailRow>,
    /// Whether the client holds the Mail container back to its first item; until then,
    /// older items may be read back.
    pub at_start: bool,
}

/// A mail conversation that Home lists (decision 0078): one that waits on the user or on others,
/// asks for their decision, or that they starred. Shown by its newest item in the mailbox that
/// makes it theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts Home shows about a conversation, not one state"
)]
pub struct HomeMail {
    /// The conversation: its first item's id.
    pub conversation: String,
    /// Its newest item in `mailbox`.
    pub item: String,
    /// The mailbox it is in: the user's own, or a role mailbox's they claimed it in.
    pub mailbox: String,
    /// That item's sender: the audience of the mailbox it was sent from.
    pub from: String,
    /// Who wrote it.
    pub author: String,
    /// Its subject.
    pub subject: String,
    /// The start of its text.
    pub snippet: String,
    /// When it was sent.
    pub at: String,
    /// Whether any of its items in `mailbox` is unread.
    pub unread: bool,
    /// Whether the user starred any of them.
    pub starred: bool,
    /// When a response from the mailbox is asked for by, while none has been written.
    pub waiting_on_me: Option<String>,
    /// When a response to the mailbox's mail is asked for by, while nobody has answered.
    pub waiting_on_others: Option<String>,
    /// Whether an item asks the user to approve or decline it, and they have not.
    pub awaiting_decision: bool,
    /// Its ticket, if it is one assigned to the user (decision 0103).
    pub ticket: Option<MailTicket>,
    /// Whether it holds mail the user is sending that is not sent yet.
    pub pending: bool,
}

/// A recipient's decision on an item that asks for approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailDecision {
    /// Who decided.
    pub by: String,
    /// `approved` or `declined`.
    pub decision: String,
    /// Whether it is the user's, not final yet.
    pub pending: bool,
}

/// That a reader opened an item the user sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailReceipt {
    /// Who.
    pub reader: String,
    /// When they first opened it.
    pub at: String,
}

/// An item filed in one of the user's mailboxes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailFiling {
    /// The mailbox.
    pub mailbox: String,
    /// `archive`, or a folder's id.
    pub folder: String,
}

/// One item, as a conversation shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts the UI shows about an item, not one state"
)]
pub struct MailItemView {
    /// Its id.
    pub id: String,
    /// Its conversation.
    pub conversation: String,
    /// Who wrote it.
    pub author: String,
    /// The audience of the mailbox it was sent from.
    pub from: String,
    /// To, Cc and Bcc: the Bcc holds only what the user may see (decision 0030).
    pub to: Vec<String>,
    /// Cc.
    pub cc: Vec<String>,
    /// Bcc.
    pub bcc: Vec<String>,
    /// Its subject.
    pub subject: String,
    /// Its body, as rich text.
    #[ts(type = "Record<string, unknown> | null")]
    pub body: Option<Value>,
    /// The files it attaches, in order (decision 0076).
    pub attachments: Vec<AttachmentView>,
    /// When it was sent.
    pub at: String,
    /// The item it answers.
    pub reply_to: Option<String>,
    /// The item it forwards.
    pub forwarded: Option<String>,
    /// `away` or `forwarded` for mail Mail sent by itself (decision 0067).
    pub auto: Option<String>,
    /// `low` or `high`, if not normal.
    pub importance: Option<String>,
    /// When a response is asked for by.
    pub respond_by: Option<String>,
    /// Whether it asks its recipients to approve or decline it.
    pub approval: bool,
    /// The decisions on it.
    pub decisions: Vec<MailDecision>,
    /// The standing claim in each role mailbox it reached.
    pub claims: Vec<MailClaim>,
    /// For a conversation's first item, its ticket in each support mailbox (decision 0103).
    pub tickets: Vec<MailTicket>,
    /// Whether it is an internal note in a ticket, which only the mailbox's people read and
    /// which is never sent outside (decision 0103).
    pub note: bool,
    /// Whether the user has read it; what they wrote is read.
    pub read: bool,
    /// Whether the user starred it.
    pub starred: bool,
    /// The user's labels on it.
    pub labels: Vec<String>,
    /// Where the user filed it.
    pub filed: Vec<MailFiling>,
    /// Who has opened it, if the user sent it.
    pub receipts: Vec<MailReceipt>,
    /// Whether it is mail the user is sending that is not sent yet. Their other changes to
    /// it, such as reading, starring or filing it, show at once and are not marked.
    pub pending: bool,
    /// If Mail refused to send it.
    pub refused: Option<RefusedPost>,
    /// For mail from outside, what the gateway found (decision 0098).
    pub outside: Option<MailFromOutside>,
    /// For mail sent outside, what happened to each outside recipient (decision 0099), by
    /// contact.
    pub delivery: Vec<MailDelivery>,
}

/// What the gateway found in mail from outside (decision 0098).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailFromOutside {
    /// The sender's checks.
    pub checks: MailChecks,
    /// `spam`, `forged` or `failed`, if it was held in quarantine.
    pub quarantine: Option<String>,
    /// When it was let through, if it was held.
    pub released: Option<String>,
    /// Its sanitised HTML, a file, if it had any: `Account::mail_html` reads it.
    pub html: Option<String>,
    /// The remote images its HTML names, which load only when asked.
    pub remote_images: Vec<String>,
    /// How many attachments it had past those kept as files.
    #[ts(type = "number")]
    pub more_attachments: u64,
    /// The message as it came, a file.
    pub original: Option<String>,
    /// Whether it says it was sent by itself, as lists and bounces are.
    pub automatic: bool,
    /// Where its sender asks for answers to go (its `Reply-To`), when that is not to the
    /// sender: a reply is addressed to these.
    pub answer_to: Vec<MailAnswerTo>,
}

/// An address a message from outside asks for its answers to go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailAnswerTo {
    /// The address.
    pub address: String,
    /// The name written with it, if any.
    pub name: Option<String>,
}

/// How a sender fared in the gateway's checks: `pass`, `fail` or `none` for each.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailChecks {
    /// SPF.
    pub spf: String,
    /// DKIM.
    pub dkim: String,
    /// DMARC.
    pub dmarc: String,
    /// The spam score, of which 5 or more is held.
    pub score: Option<f64>,
    /// Whether the checks could not run.
    pub failed: bool,
    /// Whether it is a notice the server made from the relay's signed report of a failure,
    /// not mail that came through the gateway, so the sender's checks do not apply (decision
    /// 0102).
    pub relayed: bool,
}

/// What happened to mail sent to someone outside (decision 0099).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailDelivery {
    /// The contact.
    pub contact: String,
    /// `waiting`, `sent` or `failed`.
    pub status: String,
    /// When it last changed.
    pub at: String,
    /// What their server said, if it said anything.
    pub reply: Option<String>,
    /// While waiting, when it is tried next.
    pub next: Option<String>,
}

/// Reads the gateway's checks, as it keeps them on an item: `mx.example; spf=pass …;
/// dkim=pass …; dmarc=pass …; score=0.5 RULE=0.5; scan=clean`.
fn read_checks(text: &str) -> MailChecks {
    let mut found: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for word in text.split(|c: char| c == ';' || c.is_whitespace()) {
        if let Some((name, value)) = word.split_once('=') {
            found.entry(name).or_default().push(value);
        }
    }
    let result = |name: &str| {
        let values = found.get(name).map(Vec::as_slice).unwrap_or_default();
        if values.contains(&"pass") {
            "pass"
        } else if values
            .iter()
            .any(|v| matches!(*v, "fail" | "softfail" | "permerror" | "policy"))
        {
            "fail"
        } else {
            "none"
        }
        .to_owned()
    };
    MailChecks {
        spf: result("spf"),
        dkim: result("dkim"),
        dmarc: result("dmarc"),
        score: found
            .get("score")
            .and_then(|v| v.first())
            .and_then(|v| v.parse().ok()),
        failed: found.get("checks").is_some_and(|v| v.contains(&"failed")),
        relayed: found.contains_key("relay")
            && found.get("signature").is_some_and(|v| v.contains(&"pass")),
    }
}

/// What the gateway found in an item from outside, if it is one.
fn from_outside(body: &Value, released: Option<String>) -> Option<MailFromOutside> {
    if body.get("external") != Some(&Value::Bool(true)) {
        return None;
    }
    Some(MailFromOutside {
        checks: read_checks(&text(body, "checks").unwrap_or_default()),
        quarantine: text(body, "quarantine"),
        released,
        html: text(body, "html"),
        remote_images: texts(body, "remote_images"),
        more_attachments: body
            .get("more_attachments")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        original: text(body, "original"),
        automatic: body.get("automatic") == Some(&Value::Bool(true)),
        answer_to: body
            .get("answer_to")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|a| {
                        Some(MailAnswerTo {
                            address: text(a, "address")?,
                            name: text(a, "name"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// A conversation: its items, oldest first, and the user's drafts answering it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailConversationView {
    /// Its items, oldest first.
    pub items: Vec<MailItemView>,
    /// The user's drafts replying to or forwarding one of them.
    pub drafts: Vec<MailDraftView>,
}

/// Mail the user is writing, as the UI hands it to the core.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Composed {
    /// The mailbox to send from: by default, the user's own.
    #[serde(default)]
    pub from: Option<String>,
    /// Its subject.
    #[serde(default)]
    pub subject: String,
    /// Its body, as rich text.
    #[serde(default)]
    #[ts(type = "Record<string, unknown> | null")]
    pub body: Option<Value>,
    /// People, groups and mailboxes, by principal.
    #[serde(default)]
    pub to: Vec<String>,
    /// Cc.
    #[serde(default)]
    pub cc: Vec<String>,
    /// Bcc.
    #[serde(default)]
    pub bcc: Vec<String>,
    /// The item it answers.
    #[serde(default)]
    pub reply_to: Option<String>,
    /// The item it forwards.
    #[serde(default)]
    pub forwarded: Option<String>,
    /// `low`, `normal` or `high`.
    #[serde(default)]
    pub importance: Option<String>,
    /// When a response is asked for by, an RFC 3339 time.
    #[serde(default)]
    pub respond_by: Option<String>,
    /// Whether it asks its recipients to approve or decline it.
    #[serde(default)]
    pub approval: bool,
    /// Whether it is an internal note in a ticket, to the ticket's mailbox alone
    /// (decision 0103).
    #[serde(default)]
    pub note: bool,
    /// The files it attaches, by id: from `attachFile`, or the forwarded item's, which the
    /// user may pass on (decisions 0076, 0077). Images in the body are attached too.
    #[serde(default)]
    pub attachments: Vec<String>,
}

/// One of the user's drafts (decision 0067).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailDraftView {
    /// Its id, which the item will have when it is sent.
    pub id: String,
    /// What it holds.
    pub mail: Composed,
    /// The files it attaches, as `mail.attachments` names them, with what this device knows
    /// of each: name, size, and how far its upload has gone.
    pub files: Vec<AttachmentView>,
    /// When it is to be sent, if it is scheduled.
    pub send_at: Option<String>,
    /// When it was last saved.
    pub saved_at: String,
    /// Whether the user's last change to it is not final yet.
    pub pending: bool,
}

/// The user's signature in one of their mailboxes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailSignature {
    /// The mailbox.
    pub mailbox: String,
    /// The signature, as rich text.
    #[ts(type = "Record<string, unknown>")]
    pub body: Value,
}

/// One of the user's templates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailTemplate {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The subject it fills in.
    pub subject: Option<String>,
    /// The body it fills in, as rich text.
    #[ts(type = "Record<string, unknown> | null")]
    pub body: Option<Value>,
}

/// A rule that files the user's incoming mail (decision 0067): every condition given must
/// hold, and then each action given is taken.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailRule {
    /// Its id; the order rules were made in is the order they run.
    #[serde(default)]
    pub id: String,
    /// Sent by any of these people or mailboxes.
    #[serde(default)]
    pub from: Vec<String>,
    /// Its subject contains this, ignoring case.
    #[serde(default)]
    pub subject: Option<String>,
    /// Addressed to this mailbox of the user's.
    #[serde(default)]
    pub mailbox: Option<String>,
    /// Files it here: `archive` or a folder's id.
    #[serde(default)]
    pub folder: Option<String>,
    /// Puts this label on it.
    #[serde(default)]
    pub label: Option<String>,
    /// Stars it.
    #[serde(default)]
    pub star: bool,
    /// Marks it read.
    #[serde(default)]
    pub read: bool,
}

/// The user's out-of-office reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailAway {
    /// When it starts, an RFC 3339 time.
    pub starts: String,
    /// When it ends.
    pub ends: String,
    /// The reply's subject.
    pub subject: String,
    /// The reply's body, as rich text.
    #[serde(default)]
    #[ts(type = "Record<string, unknown> | null")]
    pub body: Option<Value>,
}

/// What the user has set up for their mail (decision 0067).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailSettings {
    /// Their signatures, by mailbox.
    pub signatures: Vec<MailSignature>,
    /// Their templates, by name.
    pub templates: Vec<MailTemplate>,
    /// Their rules, in the order they run.
    pub rules: Vec<MailRule>,
    /// Their out-of-office reply.
    pub away: Option<MailAway>,
    /// Who their mail is forwarded to.
    pub forwarding: Vec<String>,
    /// The domains whose remote images load without asking (decision 0100).
    pub images: Vec<String>,
    /// Whether one of their changes to these is not final yet.
    pub pending: bool,
}

// -- Reading --------------------------------------------------------------------------------

/// Whether a response is owed in a conversation, its items oldest first, as seen from the
/// mailbox whose audience is `audience` (spec 8.3, decision 0069). The latest item asking for a
/// response by a time decides: if the mailbox sent it, it waits on others until someone else
/// writes in the conversation; if it was addressed to the mailbox (or, for the user's own, to one
/// of their plain `groups`), it waits on the mailbox until the mailbox writes. Mail that Mail sent
/// by itself, such as an out-of-office reply, answers nothing. Returns (on the mailbox, on others),
/// each the time asked for.
fn waiting(
    items: &[&Held],
    audience: &str,
    groups: &BTreeSet<&str>,
) -> (Option<String>, Option<String>) {
    let Some(at) = items
        .iter()
        .rposition(|i| text(&i.body, "respond_by").is_some())
    else {
        return (None, None);
    };
    let Some(asked) = items.get(at) else {
        return (None, None);
    };
    let by = text(&asked.body, "respond_by");
    let later = items.get(at + 1..).unwrap_or_default();
    let replies = || {
        later
            .iter()
            .filter(|i| i.body.get("auto").is_none_or(Value::is_null))
    };
    if asked.from() == audience {
        let answered = replies().any(|i| i.from() != audience);
        (None, if answered { None } else { by })
    } else if asked.addressed_to(audience) || groups.iter().any(|g| asked.addressed_to(g)) {
        let answered = replies().any(|i| i.from() == audience);
        (if answered { None } else { by }, None)
    } else {
        (None, None)
    }
}

/// The ticket a conversation is in `mailbox`, with the first item that holds it, from the
/// conversation's items.
fn ticket_in<'a>(
    all: &[&'a Held],
    conversation: &str,
    mailbox: &str,
) -> Option<(&'a Held, &'a MailTicket)> {
    let first = all.iter().find(|i| i.id.to_string() == conversation)?;
    let ticket = first.tickets.iter().find(|t| t.mailbox == mailbox)?;
    Some((*first, ticket))
}

fn text(value: &Value, field: &str) -> Option<String> {
    value.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn texts(value: &Value, field: &str) -> Vec<String> {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The conversation an item is in: its own id when it starts one.
fn conversation_of(item: &Object) -> String {
    text(&item.body, "conversation").unwrap_or_else(|| item.id.to_string())
}

/// The start of an item's text, on one line.
fn snippet(body: Option<&Value>) -> String {
    let Some(body) = body else {
        return String::new();
    };
    let plain = rich_text::plain_text(body);
    plain
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(SNIPPET_CHARS)
        .collect()
}

/// One item and the user's marks on it, with their changes not yet final applied.
#[derive(Debug, Clone)]
struct Held {
    id: ObjectId,
    conversation: String,
    author: PrincipalId,
    body: Value,
    at: String,
    read: bool,
    starred: bool,
    labels: BTreeSet<String>,
    /// Where the user filed it, by mailbox.
    filed: BTreeMap<String, String>,
    decisions: Vec<MailDecision>,
    /// Every claim, oldest first: (mailbox, by, done, pending).
    claims: Vec<MailClaim>,
    tickets: Vec<MailTicket>,
    receipts: Vec<MailReceipt>,
    pending: bool,
    refused: Option<RefusedPost>,
    outside: Option<MailFromOutside>,
    delivery: Vec<MailDelivery>,
}

impl Held {
    fn principals(&self, field: &str) -> Vec<String> {
        texts(&self.body, field)
    }

    fn addressed_to(&self, principal: &str) -> bool {
        ["to", "cc", "bcc"]
            .iter()
            .any(|f| self.principals(f).iter().any(|p| p == principal))
    }

    fn from(&self) -> String {
        text(&self.body, "from").unwrap_or_default()
    }

    /// The standing claim in each mailbox: the earliest.
    fn standing(&self) -> Vec<MailClaim> {
        let mut seen = BTreeSet::new();
        self.claims
            .iter()
            .filter(|c| seen.insert(c.mailbox.clone()))
            .cloned()
            .collect()
    }

    fn view(&self) -> MailItemView {
        let field = |f: &str| text(&self.body, f);
        MailItemView {
            id: self.id.to_string(),
            conversation: self.conversation.clone(),
            author: self.author.to_string(),
            from: self.from(),
            to: self.principals("to"),
            cc: self.principals("cc"),
            bcc: self.principals("bcc"),
            subject: field("subject").unwrap_or_default(),
            body: self.body.get("body").filter(|b| !b.is_null()).cloned(),
            attachments: unresolved(&self.body),
            at: self.at.clone(),
            reply_to: field("reply_to"),
            forwarded: field("forwarded"),
            auto: field("auto"),
            importance: field("importance").filter(|i| i != "normal"),
            respond_by: field("respond_by"),
            approval: self.body.get("approval") == Some(&Value::Bool(true)),
            decisions: self.decisions.clone(),
            claims: self.standing(),
            tickets: self.tickets.clone(),
            note: self.body.get("note") == Some(&Value::Bool(true)),
            read: self.read,
            starred: self.starred,
            labels: self.labels.iter().cloned().collect(),
            filed: self
                .filed
                .iter()
                .map(|(mailbox, folder)| MailFiling {
                    mailbox: mailbox.clone(),
                    folder: folder.clone(),
                })
                .collect(),
            receipts: self.receipts.clone(),
            pending: self.pending,
            refused: self.refused.clone(),
            outside: self.outside.clone(),
            delivery: self.delivery.clone(),
        }
    }

    /// Whether it failed to reach someone outside.
    fn undelivered(&self) -> bool {
        self.delivery.iter().any(|d| d.status == "failed")
    }
}

/// The last mailroom made, for whom, and how many rows the store had changed then. Every
/// write changes rows, and a mailroom is made from the store alone, so while the count is
/// the same it is still right.
#[derive(Default)]
pub(crate) struct MailroomCache(RefCell<Option<(u64, PrincipalId, Arc<Mailroom>)>>);

/// Everything the views are made from: the user's mail, their marks, what they keep, and
/// their changes not yet final.
pub(crate) struct Mailroom {
    user: PrincipalId,
    directory: DirectoryView,
    container: Option<Object>,
    /// The user's own annotations on the Mail container, by kind and key.
    kept: BTreeMap<(String, String), Value>,
    /// When each was set.
    kept_at: BTreeMap<(String, String), String>,
    /// Kinds whose last change is not final.
    kept_pending: BTreeSet<(String, String)>,
    items: Vec<Held>,
    /// Mail from outside held in quarantine, which is in no list but the Quarantine.
    quarantined: Vec<Held>,
}

/// Whether one of the user's changes to Mail, not final, keeps `key` of `kind` on the container
/// (with its value) or drops it, as Mail will.
fn kept_change(p: &Pending<'_>) -> Option<(&'static str, String, Option<Value>)> {
    let input = p.input;
    let id = || text(input, "id").unwrap_or_default();
    let pick = |fields: &[&str]| {
        let mut value = Map::new();
        for f in fields {
            if let Some(v) = input.get(*f).filter(|v| !v.is_null()) {
                value.insert((*f).to_owned(), v.clone());
            }
        }
        Some(Value::Object(value))
    };
    Some(match p.name {
        "folder.save" => (kinds::FOLDER, id(), pick(&["name"])),
        "folder.delete" => (kinds::FOLDER, id(), None),
        "label.save" => (kinds::LABEL, id(), pick(&["name"])),
        "label.delete" => (kinds::LABEL, id(), None),
        "draft.save" => {
            let mut value = input.clone();
            if let Some(map) = value.as_object_mut() {
                map.remove("id");
            }
            (kinds::DRAFT, id(), Some(value))
        }
        // Sending a draft clears it (decision 0067).
        "draft.clear" | "mail.send" => (kinds::DRAFT, id(), None),
        "signature.save" => (
            kinds::SIGNATURE,
            text(input, "mailbox").unwrap_or_default(),
            pick(&["body"]),
        ),
        "signature.clear" => (
            kinds::SIGNATURE,
            text(input, "mailbox").unwrap_or_default(),
            None,
        ),
        "template.save" => (kinds::TEMPLATE, id(), pick(&["name", "subject", "body"])),
        "template.delete" => (kinds::TEMPLATE, id(), None),
        "rule.save" => (
            kinds::RULE,
            id(),
            pick(&[
                "from", "subject", "mailbox", "folder", "label", "star", "read",
            ]),
        ),
        "rule.delete" => (kinds::RULE, id(), None),
        "away.set" => (
            kinds::AWAY,
            String::new(),
            pick(&["starts", "ends", "subject", "body"]),
        ),
        "away.clear" => (kinds::AWAY, String::new(), None),
        "forwarding.set" => (kinds::FORWARDING, String::new(), pick(&["to"])),
        "forwarding.clear" => (kinds::FORWARDING, String::new(), None),
        "images.always" => (
            kinds::IMAGES,
            text(input, "domain")?.to_ascii_lowercase(),
            Some(json!({})),
        ),
        "images.ask" => (
            kinds::IMAGES,
            text(input, "domain")?.to_ascii_lowercase(),
            None,
        ),
        _ => return None,
    })
}

impl LocalStore {
    /// What Mail's views are made from, for `user`: made again only when the store has
    /// changed since it was last made.
    fn mailroom(&self, user: PrincipalId) -> Result<Arc<Mailroom>> {
        let changes = self.conn.total_changes();
        if let Some((at, whose, room)) = self.mailroom.0.borrow().as_ref()
            && *at == changes
            && *whose == user
        {
            return Ok(Arc::clone(room));
        }
        let room = Arc::new(self.make_mailroom(user)?);
        *self.mailroom.0.borrow_mut() = Some((changes, user, Arc::clone(&room)));
        Ok(room)
    }

    fn make_mailroom(&self, user: PrincipalId) -> Result<Mailroom> {
        let entries = self.outbox()?;
        let pending = pending_of(&entries, APP, "mail.send");
        let directory = self.directory()?.unwrap_or_default();
        let container = self
            .objects_of_type(builtin::mail_container().as_str())?
            .into_iter()
            .next();

        // What the user keeps on the container.
        let mut kept = BTreeMap::new();
        let mut kept_at = BTreeMap::new();
        if let Some(container) = &container {
            for a in self.annotations(container.id)? {
                if a.holder == Some(user) && kinds::KEPT.contains(&a.kind.as_str()) {
                    let key = (a.kind.as_str().to_owned(), a.key.clone());
                    kept_at.insert(key.clone(), rfc3339(a.set_at));
                    kept.insert(key, a.value);
                }
            }
        }
        let mut kept_pending = BTreeSet::new();
        for p in pending.iter().filter(|p| !p.refused) {
            let Some((kind, key, value)) = kept_change(p) else {
                continue;
            };
            let at = (kind.to_owned(), key);
            match value {
                Some(value) => {
                    kept_at.insert(at.clone(), rfc3339(p.change.created_at));
                    kept.insert(at.clone(), value);
                }
                None => {
                    kept.remove(&at);
                }
            }
            kept_pending.insert(at);
        }

        // The marks on items, by item.
        let mut marks: BTreeMap<ObjectId, Vec<Annotation>> = BTreeMap::new();
        for kind in kinds::ON_ITEMS {
            for a in self.annotations_of_kind(kind)? {
                marks.entry(a.object).or_default().push(a);
            }
        }
        let mut items = Vec::new();
        let mut quarantined = Vec::new();
        let mut shown = BTreeSet::new();
        for object in self.objects_of_type(builtin::mail_item().as_str())? {
            let held = marks.remove(&object.id).unwrap_or_default();
            shown.insert(object.id);
            // Mail from outside held in quarantine is in no list until it is released
            // (decision 0098); the Quarantine shows it (decision 0100).
            if object.body.get("quarantine").is_some_and(|q| !q.is_null())
                && !held.iter().any(|a| a.kind.as_str() == kinds::RELEASED)
            {
                quarantined.push(held_item(&object, &held, user));
                continue;
            }
            items.push(held_item(&object, &held, user));
        }
        // Mail being sent, which the client does not hold yet.
        for p in &pending {
            if p.name != "mail.send" {
                continue;
            }
            let Some(id) = p.id("id") else { continue };
            if shown.insert(id) {
                items.push(self.sending(p, id, user, &directory)?);
            }
        }
        for item in &mut items {
            apply(item, &pending, user);
        }
        self.resolve_ticket_issues(&mut items)?;
        // What the user deleted from the Trash is gone, for them, from every list and
        // conversation (decision 0080).
        items.retain(|i| !i.filed.values().any(|f| f == DELETED));
        Ok(Mailroom {
            user,
            directory,
            container,
            kept,
            kept_at,
            kept_pending,
            items,
            quarantined,
        })
    }

    /// Each ticket's issues as the device holds them; one it does not hold is left out, as the
    /// user cannot view it (decision 0106).
    fn resolve_ticket_issues(&self, items: &mut [Held]) -> Result<()> {
        let mut seen: BTreeMap<String, Option<TicketIssue>> = BTreeMap::new();
        for item in items.iter_mut() {
            for ticket in &mut item.tickets {
                let mut shown = Vec::new();
                for named in ticket.issues.drain(..) {
                    if !seen.contains_key(&named.id) {
                        let held = self.ticket_issue(&named.id)?;
                        seen.insert(named.id.clone(), held);
                    }
                    let held = seen.get(&named.id).cloned().flatten();
                    if let Some(mut issue) = held {
                        issue.pending = named.pending;
                        shown.push(issue);
                    }
                }
                ticket.issues = shown;
            }
        }
        Ok(())
    }

    /// Mail the user is sending, as Mail will make it.
    fn sending(
        &self,
        p: &Pending<'_>,
        id: ObjectId,
        user: PrincipalId,
        directory: &DirectoryView,
    ) -> Result<Held> {
        let input = p.input;
        let user_text = user.to_string();
        let from = text(input, "from")
            .and_then(|m| directory.mailboxes.iter().find(|b| b.id == m))
            .or_else(|| {
                directory
                    .mailboxes
                    .iter()
                    .find(|b| b.user.as_deref() == Some(user_text.as_str()))
            })
            .map(|b| b.audience.clone());
        // Mail resolves a person to their mailbox's audience; shown so at once.
        let resolve = |field: &str| -> Vec<String> {
            texts(input, field)
                .into_iter()
                .map(|p| {
                    directory
                        .mailboxes
                        .iter()
                        .find(|b| b.user.as_deref() == Some(p.as_str()))
                        .map_or(p, |b| b.audience.clone())
                })
                .collect()
        };
        let conversation = match text(input, "reply_to").and_then(|r| r.parse().ok()) {
            Some(answered) => self
                .object(answered)?
                .map_or_else(|| answered.to_string(), |o| conversation_of(&o)),
            None => id.to_string(),
        };
        let mut body = Map::new();
        for field in [
            "subject",
            "body",
            "attachments",
            "reply_to",
            "forwarded",
            "importance",
            "respond_by",
            "approval",
        ] {
            if let Some(v) = input.get(field).filter(|v| !v.is_null()) {
                body.insert(field.to_owned(), v.clone());
            }
        }
        if let Some(from) = from {
            body.insert("from".into(), json!(from));
        }
        for field in ["to", "cc", "bcc"] {
            body.insert(field.into(), json!(resolve(field)));
        }
        body.insert("conversation".into(), json!(conversation));
        Ok(Held {
            id,
            conversation,
            author: user,
            body: Value::Object(body),
            at: rfc3339(p.change.created_at),
            read: true,
            starred: false,
            labels: BTreeSet::new(),
            filed: BTreeMap::new(),
            decisions: Vec::new(),
            claims: Vec::new(),
            tickets: Vec::new(),
            receipts: Vec::new(),
            pending: !p.refused,
            refused: p.refused.then(|| RefusedPost {
                change: p.change.mutation.id.to_string(),
                refusal: p.change.outcome.as_ref().map_or(Refusal::NotFound, refusal),
            }),
            outside: None,
            delivery: Vec::new(),
        })
    }

    /// Mail's navigation for `user`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn mail_navigation(&self, user: PrincipalId) -> Result<MailNavigation> {
        let room = self.mailroom(user)?;
        let mut mailboxes: Vec<MailboxEntry> = room
            .mailboxes()
            .into_iter()
            .map(|(mailbox, own)| {
                let unread = room
                    .in_folder(mailbox, own, &MailFolder::Inbox)
                    .filter(|i| !i.read)
                    .count();
                MailboxEntry {
                    id: mailbox.id.clone(),
                    audience: mailbox.audience.clone(),
                    kind: if mailbox.user.is_some() {
                        "personal"
                    } else {
                        "role"
                    }
                    .to_owned(),
                    user: mailbox.user.clone(),
                    address: mailbox.address.clone(),
                    name: mailbox.name.clone(),
                    own,
                    unread: u64::try_from(unread).unwrap_or(u64::MAX),
                    delegates: if own {
                        mailbox.delegates.clone()
                    } else {
                        Vec::new()
                    },
                    ticket_key: mailbox.ticket_key.clone(),
                }
            })
            .collect();
        let person = |id: &Option<String>| {
            room.directory
                .people
                .iter()
                .find(|p| Some(&p.id) == id.as_ref())
                .map(|p| p.name.clone())
        };
        mailboxes
            .sort_by_cached_key(|m| (!m.own, m.kind == "role", person(&m.user), m.address.clone()));
        Ok(MailNavigation {
            container: room.container.as_ref().map(|c| c.id.to_string()),
            mailboxes,
            folders: room.tags(kinds::FOLDER),
            labels: room.tags(kinds::LABEL),
            drafts: u64::try_from(room.of_kind(kinds::DRAFT).count()).unwrap_or(u64::MAX),
            quarantined: u64::try_from(room.quarantined.len()).unwrap_or(u64::MAX),
            at_start: match &room.container {
                Some(c) => self.history_complete(c.id)?,
                None => false,
            },
        })
    }

    /// One of a mailbox's lists, for `user`. A mailbox that is not theirs has nothing in it.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn mail_list(
        &self,
        user: PrincipalId,
        mailbox: ObjectId,
        folder: &MailFolder,
    ) -> Result<MailList> {
        let room = self.mailroom(user)?;
        let at_start = match &room.container {
            Some(c) => self.history_complete(c.id)?,
            None => false,
        };
        let id = mailbox.to_string();
        let Some((mailbox, own)) = room.mailboxes().into_iter().find(|(m, _)| m.id == id) else {
            return Ok(MailList {
                rows: Vec::new(),
                at_start,
            });
        };
        let role = mailbox.user.is_none();
        let mut by_conversation: BTreeMap<&str, Vec<&Held>> = BTreeMap::new();
        for item in room.in_folder(mailbox, own, folder) {
            by_conversation
                .entry(item.conversation.as_str())
                .or_default()
                .push(item);
        }
        // Every item held in each conversation, oldest first: outside Sent, a row shows its
        // conversation's newest, as Mac mail shows a thread, though only some of them are in
        // this list. Made once, so that no row reads every item again.
        let whole = room.conversations();
        let groups = if own {
            room.plain_groups()
        } else {
            BTreeSet::new()
        };
        let sent = matches!(folder, MailFolder::Sent);
        let mut rows: Vec<MailRow> = by_conversation
            .into_iter()
            .filter_map(|(conversation, mut items)| {
                items.sort_by_key(|i| i.id);
                let newest = *items.last()?;
                let all = whole.get(conversation).map_or(&[][..], Vec::as_slice);
                let (shown, count) = match all.last() {
                    Some(last) if !sent => (*last, all.len()),
                    _ => (newest, items.len()),
                };
                let view = shown.view();
                let waiting = waiting(all, &mailbox.audience, &groups);
                let ticket = ticket_in(all, conversation, &mailbox.id);
                // A ticket's assignee holds the claim on its first item.
                let claimed = ticket.map_or(newest, |(first, _)| first);
                Some(MailRow {
                    conversation: conversation.to_owned(),
                    item: view.id.clone(),
                    items: all.iter().map(|i| i.id.to_string()).collect(),
                    received: all
                        .iter()
                        .rev()
                        .find(|i| i.author != user)
                        .map(|i| i.id.to_string()),
                    from: view.from.clone(),
                    author: view.author.clone(),
                    to: newest.view().to,
                    subject: view.subject.clone(),
                    snippet: snippet(view.body.as_ref()),
                    at: view.at.clone(),
                    count: u64::try_from(count).unwrap_or(u64::MAX),
                    unread: items.iter().any(|i| !i.read),
                    starred: items.iter().any(|i| i.starred),
                    importance: view.importance.clone(),
                    respond_by: view.respond_by.clone(),
                    waiting_on_me: waiting.0,
                    waiting_on_others: waiting.1,
                    awaiting_decision: items.iter().any(|i| room.awaits_decision(i)),
                    claim: role
                        .then(|| {
                            claimed
                                .standing()
                                .into_iter()
                                .find(|c| c.mailbox == mailbox.id)
                        })
                        .flatten(),
                    ticket: ticket.map(|(_, t)| t.clone()),
                    labels: items
                        .iter()
                        .flat_map(|i| i.labels.iter().cloned())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    pending: items.iter().any(|i| i.pending),
                    attached: items
                        .iter()
                        .any(|i| !crate::attachments::ids_in(&i.body).is_empty()),
                    refused: view.refused,
                    held: None,
                    undelivered: items.iter().any(|i| i.undelivered()),
                    outside: items.iter().any(|i| i.outside.is_some()),
                })
            })
            .collect();
        rows.sort_by(|a, b| b.item.cmp(&a.item));
        Ok(MailList { rows, at_start })
    }

    /// The Quarantine: mail from outside held for any of the user's mailboxes (decisions 0098,
    /// 0100), the newest first, one row for each item, by the item's id.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn mail_quarantine(&self, user: PrincipalId) -> Result<MailList> {
        let room = self.mailroom(user)?;
        let mut rows: Vec<MailRow> = room
            .quarantined
            .iter()
            .map(|item| {
                let view = item.view();
                MailRow {
                    conversation: view.id.clone(),
                    item: view.id.clone(),
                    items: vec![view.id.clone()],
                    received: Some(view.id.clone()),
                    from: view.from.clone(),
                    author: view.author.clone(),
                    to: view.to.clone(),
                    subject: view.subject.clone(),
                    snippet: snippet(view.body.as_ref()),
                    at: view.at.clone(),
                    count: 1,
                    unread: false,
                    starred: false,
                    importance: None,
                    respond_by: None,
                    waiting_on_me: None,
                    waiting_on_others: None,
                    awaiting_decision: false,
                    claim: None,
                    ticket: None,
                    labels: Vec::new(),
                    attached: !crate::attachments::ids_in(&item.body).is_empty(),
                    pending: item.pending,
                    refused: None,
                    held: view.outside.and_then(|o| o.quarantine),
                    undelivered: false,
                    outside: true,
                }
            })
            .collect();
        rows.sort_by(|a, b| b.item.cmp(&a.item));
        Ok(MailList {
            rows,
            at_start: match &room.container {
                Some(c) => self.history_complete(c.id)?,
                None => false,
            },
        })
    }

    /// A conversation's items the user can view, oldest first, and their drafts answering it.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn mail_conversation(
        &self,
        user: PrincipalId,
        conversation: ObjectId,
    ) -> Result<MailConversationView> {
        let room = self.mailroom(user)?;
        let id = conversation.to_string();
        // Held mail is read alone, by its own id, in the Quarantine (decision 0100).
        if let Some(held) = room.quarantined.iter().find(|i| i.id == conversation) {
            let mut item = held.view();
            self.resolve_attachments(&mut item.attachments)?;
            return Ok(MailConversationView {
                items: vec![item],
                drafts: Vec::new(),
            });
        }
        let mut items: Vec<&Held> = room.items.iter().filter(|i| i.conversation == id).collect();
        items.sort_by_key(|i| i.id);
        let ids: BTreeSet<String> = items.iter().map(|i| i.id.to_string()).collect();
        let drafts = room
            .drafts()
            .into_iter()
            .filter(|d| {
                [&d.mail.reply_to, &d.mail.forwarded]
                    .into_iter()
                    .flatten()
                    .any(|i| ids.contains(i))
            })
            .collect();
        let mut items: Vec<MailItemView> = items.into_iter().map(Held::view).collect();
        let mut drafts: Vec<MailDraftView> = drafts;
        for item in &mut items {
            self.resolve_attachments(&mut item.attachments)?;
        }
        for draft in &mut drafts {
            self.resolve_attachments(&mut draft.files)?;
        }
        Ok(MailConversationView { items, drafts })
    }

    /// The user's drafts, the newest saved first.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn mail_drafts(&self, user: PrincipalId) -> Result<Vec<MailDraftView>> {
        let mut drafts = self.mailroom(user)?.drafts();
        for draft in &mut drafts {
            self.resolve_attachments(&mut draft.files)?;
        }
        Ok(drafts)
    }

    /// The mail conversations Home lists for `user` (decision 0078), newest first, leaving out
    /// what is in the Trash (decision 0080). What waits
    /// on them, or asks their decision, is in their own mailbox, or in a role mailbox where
    /// they claimed it and have not marked it done; mail in a mailbox they are a delegate for
    /// is its owner's. What they starred is in any of their mailboxes.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn home_mail(&self, user: PrincipalId) -> Result<Vec<HomeMail>> {
        let room = self.mailroom(user)?;
        let me = user.to_string();
        let mut mailboxes = room.mailboxes();
        // Their own first, so a conversation in it is shown there.
        mailboxes.sort_by_key(|(_, own)| !own);
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut listed = Vec::new();
        for (mailbox, own) in mailboxes {
            let mut by_conversation: BTreeMap<&str, Vec<&Held>> = BTreeMap::new();
            // What is in the Trash waits on nobody, and is no longer the user's to keep starred.
            for item in room
                .in_mailbox(mailbox, own)
                .filter(|i| i.filed.get(&mailbox.id).is_none_or(|f| f != TRASH))
            {
                by_conversation
                    .entry(item.conversation.as_str())
                    .or_default()
                    .push(item);
            }
            for (conversation, mut items) in by_conversation {
                if seen.contains(conversation) {
                    continue;
                }
                items.sort_by_key(|i| i.id);
                let Some(newest) = items.last().copied() else {
                    continue;
                };
                let claimed = mailbox.user.is_none()
                    && items
                        .iter()
                        .rev()
                        .find_map(|i| i.standing().into_iter().find(|c| c.mailbox == mailbox.id))
                        .is_some_and(|c| c.by == me && !c.done);
                // A ticket assigned to them is theirs until it is solved (decision 0103).
                let ticket = (mailbox.user.is_none())
                    .then(|| room.ticket(conversation, &mailbox.id))
                    .flatten()
                    .map(|(_, t)| t)
                    .filter(|t| claimed && t.status != "solved");
                let theirs = own || claimed;
                let (waiting_on_me, waiting_on_others) = if theirs {
                    room.waiting(conversation, mailbox, own)
                } else {
                    (None, None)
                };
                let awaiting_decision = theirs && items.iter().any(|i| room.awaits_decision(i));
                let starred = items.iter().any(|i| i.starred);
                if !(starred
                    || ticket.is_some()
                    || awaiting_decision
                    || waiting_on_me.is_some()
                    || waiting_on_others.is_some())
                {
                    continue;
                }
                seen.insert(conversation);
                let view = newest.view();
                listed.push(HomeMail {
                    conversation: conversation.to_owned(),
                    item: view.id,
                    mailbox: mailbox.id.clone(),
                    from: view.from,
                    author: view.author,
                    subject: view.subject,
                    snippet: snippet(view.body.as_ref()),
                    at: view.at,
                    unread: items.iter().any(|i| !i.read),
                    starred,
                    waiting_on_me,
                    waiting_on_others,
                    awaiting_decision,
                    ticket: ticket.cloned(),
                    pending: items.iter().any(|i| i.pending),
                });
            }
        }
        listed.sort_by(|a, b| b.item.cmp(&a.item));
        Ok(listed)
    }

    /// What the user has set up for their mail.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn mail_settings(&self, user: PrincipalId) -> Result<MailSettings> {
        let room = self.mailroom(user)?;
        let signatures = room
            .of_kind(kinds::SIGNATURE)
            .filter_map(|(mailbox, v)| {
                Some(MailSignature {
                    mailbox: mailbox.to_owned(),
                    body: v.get("body")?.clone(),
                })
            })
            .collect();
        let mut templates: Vec<MailTemplate> = room
            .of_kind(kinds::TEMPLATE)
            .map(|(id, v)| MailTemplate {
                id: id.to_owned(),
                name: text(v, "name").unwrap_or_default(),
                subject: text(v, "subject"),
                body: v.get("body").filter(|b| !b.is_null()).cloned(),
            })
            .collect();
        templates.sort_by(|a, b| a.name.cmp(&b.name));
        let rules = room
            .of_kind(kinds::RULE)
            .map(|(id, v)| MailRule {
                id: id.to_owned(),
                from: texts(v, "from"),
                subject: text(v, "subject"),
                mailbox: text(v, "mailbox"),
                folder: text(v, "folder"),
                label: text(v, "label"),
                star: v.get("star") == Some(&Value::Bool(true)),
                read: v.get("read") == Some(&Value::Bool(true)),
            })
            .collect();
        let away = room
            .of_kind(kinds::AWAY)
            .next()
            .and_then(|(_, v)| serde_json::from_value(v.clone()).ok());
        let forwarding = room
            .of_kind(kinds::FORWARDING)
            .next()
            .map(|(_, v)| texts(v, "to"))
            .unwrap_or_default();
        let images = room
            .of_kind(kinds::IMAGES)
            .map(|(domain, _)| domain.to_owned())
            .collect();
        let settings = [
            kinds::SIGNATURE,
            kinds::TEMPLATE,
            kinds::RULE,
            kinds::AWAY,
            kinds::FORWARDING,
            kinds::IMAGES,
        ];
        Ok(MailSettings {
            signatures,
            templates,
            rules,
            away,
            forwarding,
            images,
            pending: room
                .kept_pending
                .iter()
                .any(|(kind, _)| settings.contains(&kind.as_str())),
        })
    }
}

/// An item as the server sent it, with the user's marks.
fn held_item(object: &Object, marks: &[Annotation], user: PrincipalId) -> Held {
    let own = |kind: &'static str| {
        marks
            .iter()
            .filter(move |a| a.kind.as_str() == kind && a.holder == Some(user))
    };
    let mut claims: Vec<(&Annotation, MailClaim)> = marks
        .iter()
        .filter(|a| a.kind.as_str() == kinds::CLAIM)
        .filter_map(|a| {
            Some((
                a,
                MailClaim {
                    mailbox: a.key.clone(),
                    by: a.holder?.to_string(),
                    done: a.value.get("done") == Some(&Value::Bool(true)),
                    pending: false,
                },
            ))
        })
        .collect();
    // The earlier claim stands: claims' ids are `UUIDv7`s made when first set (decision 0066).
    claims.sort_by_key(|(a, _)| a.id);
    Held {
        id: object.id,
        conversation: conversation_of(object),
        author: object.created_by,
        body: object.body.clone(),
        at: rfc3339(object.created_at),
        read: object.created_by == user || own(kinds::READ).next().is_some(),
        starred: own(kinds::FLAG).next().is_some(),
        labels: own(kinds::LABELLED).map(|a| a.key.clone()).collect(),
        filed: own(kinds::FILED)
            .filter_map(|a| Some((a.key.clone(), text(&a.value, "folder")?)))
            .collect(),
        decisions: marks
            .iter()
            .filter(|a| a.kind.as_str() == kinds::APPROVAL)
            .filter_map(|a| {
                Some(MailDecision {
                    by: a.holder?.to_string(),
                    decision: text(&a.value, "decision")?,
                    pending: false,
                })
            })
            .collect(),
        claims: claims.into_iter().map(|(_, c)| c).collect(),
        tickets: marks
            .iter()
            .filter(|a| a.kind.as_str() == kinds::TICKET)
            .filter_map(|a| {
                Some(MailTicket {
                    mailbox: a.key.clone(),
                    key: text(&a.value, "key")?,
                    number: a.value.get("number")?.as_u64()?,
                    status: text(&a.value, "status")?,
                    priority: text(&a.value, "priority").unwrap_or_else(|| "normal".into()),
                    at: text(&a.value, "at").unwrap_or_default(),
                    issues: texts(&a.value, "issues")
                        .into_iter()
                        .map(TicketIssue::named)
                        .collect(),
                    pending: false,
                })
            })
            .collect(),
        receipts: own(kinds::RECEIPT)
            .filter_map(|a| {
                Some(MailReceipt {
                    reader: a.key.clone(),
                    at: text(&a.value, "at")?,
                })
            })
            .collect(),
        pending: false,
        refused: None,
        outside: from_outside(
            &object.body,
            marks
                .iter()
                .find(|a| a.kind.as_str() == kinds::RELEASED)
                .and_then(|a| text(&a.value, "at")),
        ),
        delivery: marks
            .iter()
            .filter(|a| a.kind.as_str() == kinds::OUTGOING)
            .filter_map(|a| {
                Some(MailDelivery {
                    contact: a.key.clone(),
                    status: text(&a.value, "status")?,
                    at: text(&a.value, "at")?,
                    reply: text(&a.value, "reply"),
                    next: text(&a.value, "next"),
                })
            })
            .collect(),
    }
}

/// Shows the user's change to the ticket an item holds, not final, as Mail will apply it.
fn apply_ticket(item: &mut Held, name: &str, input: &Value) {
    let mailbox = text(input, "mailbox").unwrap_or_default();
    let issue = text(input, "issue");
    for t in item.tickets.iter_mut().filter(|t| t.mailbox == mailbox) {
        if name == "ticket.set" {
            if let Some(status) = text(input, "status") {
                t.status = status;
            }
            if let Some(priority) = text(input, "priority") {
                t.priority = priority;
            }
        } else if let Some(issue) = &issue {
            t.issues.retain(|i| i.id != *issue);
            if name == "ticket.link" {
                let mut linked = TicketIssue::named(issue.clone());
                linked.pending = true;
                t.issues.push(linked);
            }
        }
        t.pending = true;
    }
}

/// Shows the user's changes to an item that are not final, as Mail will apply them: at once,
/// like changes that are, since one Mail refuses is undone without a word (decision 0148).
/// Claims and decisions keep their own marks.
fn apply(item: &mut Held, pending: &[Pending<'_>], user: PrincipalId) {
    let me = user.to_string();
    for p in pending {
        if p.refused || p.id("item") != Some(item.id) {
            continue;
        }
        let input = p.input;
        let mailbox = || text(input, "mailbox").unwrap_or_default();
        match p.name {
            "mail.read" => item.read = true,
            "mail.unread" => item.read = false,
            "mail.flag" => item.starred = true,
            "mail.unflag" => item.starred = false,
            "mail.file" => match text(input, "folder").as_deref() {
                Some(INBOX) | None => {
                    item.filed.remove(&mailbox());
                }
                Some(folder) => {
                    item.filed.insert(mailbox(), folder.to_owned());
                }
            },
            "mail.label" | "mail.unlabel" => {
                let Some(label) = text(input, "label") else {
                    continue;
                };
                if p.name == "mail.label" {
                    item.labels.insert(label);
                } else {
                    item.labels.remove(&label);
                }
            }
            "mail.approve" | "mail.decline" => {
                if item.decisions.iter().all(|d| d.by != me) {
                    item.decisions.push(MailDecision {
                        by: me.clone(),
                        decision: if p.name == "mail.approve" {
                            "approved"
                        } else {
                            "declined"
                        }
                        .to_owned(),
                        pending: true,
                    });
                }
            }
            "mail.claim" => {
                let mailbox = mailbox();
                if !item
                    .claims
                    .iter()
                    .any(|c| c.mailbox == mailbox && c.by == me)
                {
                    item.claims.push(MailClaim {
                        mailbox,
                        by: me.clone(),
                        done: false,
                        pending: true,
                    });
                }
            }
            "mail.release" => {
                let mailbox = mailbox();
                item.claims.retain(|c| c.mailbox != mailbox || c.by != me);
            }
            "ticket.set" | "ticket.link" | "ticket.unlink" => {
                apply_ticket(item, p.name, input);
            }
            "mail.done" => {
                let mailbox = mailbox();
                let done = input.get("done").and_then(Value::as_bool).unwrap_or(true);
                for c in &mut item.claims {
                    if c.mailbox == mailbox && c.by == me {
                        c.done = done;
                        c.pending = true;
                    }
                }
            }
            _ => {}
        }
    }
}

impl Mailroom {
    /// The user's mailboxes, each with whether it is their own: those whose audience they are
    /// in. Their own is the personal mailbox that is theirs.
    fn mailboxes(&self) -> Vec<(&MailboxView, bool)> {
        let me = self.user.to_string();
        self.directory
            .mailboxes
            .iter()
            .filter_map(|m| {
                let own = m.user.as_deref() == Some(me.as_str());
                (own || self.directory.my_groups.contains(&m.audience)).then_some((m, own))
            })
            .collect()
    }

    /// The plain groups the user is in, whose mail reaches their own Inbox.
    fn plain_groups(&self) -> BTreeSet<&str> {
        let audiences: BTreeSet<&str> = self
            .directory
            .mailboxes
            .iter()
            .map(|m| m.audience.as_str())
            .collect();
        self.directory
            .my_groups
            .iter()
            .map(String::as_str)
            .filter(|g| !audiences.contains(g))
            .collect()
    }

    /// The items a mailbox holds, wherever they are filed: sent from it, or addressed to it
    /// (for the user's own, also to their plain groups).
    /// The ticket a conversation is in `mailbox`, with the first item that holds it.
    fn ticket(&self, conversation: &str, mailbox: &str) -> Option<(&Held, &MailTicket)> {
        let first = self
            .items
            .iter()
            .find(|i| i.id.to_string() == conversation)?;
        let ticket = first.tickets.iter().find(|t| t.mailbox == mailbox)?;
        Some((first, ticket))
    }

    fn in_mailbox<'a>(
        &'a self,
        mailbox: &'a MailboxView,
        own: bool,
    ) -> impl Iterator<Item = &'a Held> + 'a {
        let groups = if own {
            self.plain_groups()
        } else {
            BTreeSet::new()
        };
        self.items.iter().filter(move |item| {
            item.from() == mailbox.audience
                || item.addressed_to(&mailbox.audience)
                || groups.iter().any(|g| item.addressed_to(g))
        })
    }

    /// The items in one of a mailbox's lists.
    fn in_folder<'a>(
        &'a self,
        mailbox: &'a MailboxView,
        own: bool,
        folder: &'a MailFolder,
    ) -> impl Iterator<Item = &'a Held> + 'a {
        let groups = if own {
            self.plain_groups()
        } else {
            BTreeSet::new()
        };
        let folders: BTreeSet<String> = self
            .of_kind(kinds::FOLDER)
            .map(|(id, _)| id.to_owned())
            .collect();
        let labels: BTreeSet<String> = self
            .of_kind(kinds::LABEL)
            .map(|(id, _)| id.to_owned())
            .collect();
        self.items.iter().filter(move |item| {
            let addressed =
                item.addressed_to(&mailbox.audience) || groups.iter().any(|g| item.addressed_to(g));
            let sent = item.from() == mailbox.audience;
            let filed = item.filed.get(&mailbox.id);
            let trashed = filed.is_some_and(|f| f == TRASH);
            match folder {
                MailFolder::Inbox => addressed && filed.is_none(),
                MailFolder::Sent => sent && filed.is_none(),
                MailFolder::Archive => {
                    (addressed || sent)
                        && filed
                            .is_some_and(|f| f == ARCHIVE || (f != TRASH && !folders.contains(f)))
                }
                MailFolder::Trash => (addressed || sent) && filed.is_some_and(|f| f == TRASH),
                MailFolder::Folder { id } => {
                    (addressed || sent) && filed == Some(id) && folders.contains(id)
                }
                // What is in the Trash shows only there.
                MailFolder::Starred => (addressed || sent) && !trashed && item.starred,
                MailFolder::Label { id } => {
                    (addressed || sent)
                        && !trashed
                        && item.labels.contains(id)
                        && labels.contains(id)
                }
            }
        })
    }

    /// Every item held, by conversation, oldest first.
    fn conversations(&self) -> BTreeMap<&str, Vec<&Held>> {
        let mut whole: BTreeMap<&str, Vec<&Held>> = BTreeMap::new();
        for item in &self.items {
            whole
                .entry(item.conversation.as_str())
                .or_default()
                .push(item);
        }
        for all in whole.values_mut() {
            all.sort_by_key(|i| i.id);
        }
        whole
    }

    /// Whether a response is still owed in `conversation`, seen from `mailbox`: by it, or to it.
    fn waiting(
        &self,
        conversation: &str,
        mailbox: &MailboxView,
        own: bool,
    ) -> (Option<String>, Option<String>) {
        let groups = if own {
            self.plain_groups()
        } else {
            BTreeSet::new()
        };
        let mut items: Vec<&Held> = self
            .items
            .iter()
            .filter(|i| i.conversation == conversation)
            .collect();
        items.sort_by_key(|i| i.id);
        waiting(&items, &mailbox.audience, &groups)
    }

    /// Whether an item asks the user to approve or decline it, and they have not.
    fn awaits_decision(&self, item: &Held) -> bool {
        let me = self.user.to_string();
        item.body.get("approval") == Some(&Value::Bool(true))
            && item.author != self.user
            && item.decisions.iter().all(|d| d.by != me)
    }

    /// The user's annotations of `kind` on the container, by key.
    fn of_kind<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = (&'a str, &'a Value)> + 'a {
        self.kept
            .iter()
            .filter(move |((k, _), _)| k == kind)
            .map(|((_, key), value)| (key.as_str(), value))
    }

    /// The user's folders or labels, by name.
    fn tags(&self, kind: &str) -> Vec<MailTag> {
        let mut tags: Vec<MailTag> = self
            .of_kind(kind)
            .map(|(id, v)| MailTag {
                id: id.to_owned(),
                name: text(v, "name").unwrap_or_default(),
                pending: self
                    .kept_pending
                    .contains(&(kind.to_owned(), id.to_owned())),
            })
            .collect();
        tags.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        tags
    }

    /// The user's drafts, the newest saved first.
    fn drafts(&self) -> Vec<MailDraftView> {
        let mut drafts: Vec<MailDraftView> = self
            .of_kind(kinds::DRAFT)
            .map(|(id, v)| {
                let at = (kinds::DRAFT.to_owned(), id.to_owned());
                MailDraftView {
                    id: id.to_owned(),
                    mail: Composed {
                        from: text(v, "from"),
                        subject: text(v, "subject").unwrap_or_default(),
                        body: v.get("body").filter(|b| !b.is_null()).cloned(),
                        to: texts(v, "to"),
                        cc: texts(v, "cc"),
                        bcc: texts(v, "bcc"),
                        reply_to: text(v, "reply_to"),
                        forwarded: text(v, "forwarded"),
                        importance: text(v, "importance"),
                        respond_by: text(v, "respond_by"),
                        approval: v.get("approval") == Some(&Value::Bool(true)),
                        note: v.get("note") == Some(&Value::Bool(true)),
                        attachments: texts(v, "attachments"),
                    },
                    files: unresolved(v),
                    send_at: text(v, "send_at"),
                    saved_at: self.kept_at.get(&at).cloned().unwrap_or_default(),
                    pending: self.kept_pending.contains(&at),
                }
            })
            .collect();
        drafts.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));
        drafts
    }
}

// -- Acting ---------------------------------------------------------------------------------

/// An action of Mail's, ordered after the user's other changes to `object`.
fn act(object: ObjectId, name: &str, input: Value) -> Op {
    Op::Act {
        object,
        app: APP.to_owned(),
        name: name.to_owned(),
        target: None,
        input,
    }
}

/// Whether `op` is Mail's `name` on the same `field` value, so a later one replaces it.
fn same_action(op: &Op, names: &[&str], field: &str, value: &str) -> bool {
    matches!(op, Op::Act { app, name, input, .. }
        if app == APP
            && names.contains(&name.as_str())
            && input.get(field).and_then(Value::as_str) == Some(value))
}

/// The most sanitised HTML shown of one message: the gateway takes messages of up to 25 MiB.
const MAX_HTML: u64 = 8 * 1024 * 1024;

/// Recipients as Mail takes them: people, groups and mailboxes by id, and anyone else by email
/// address, which Mail turns into a mailbox or an external contact (decision 0099).
fn principals(list: &[String], field: &str) -> Result<Vec<String>> {
    list.iter()
        .map(|p| {
            if let Ok(id) = p.parse::<PrincipalId>() {
                return Ok(id.to_string());
            }
            scribant_model::EmailAddress::parse(p.trim())
                .map(|a| a.as_str().to_owned())
                .map_err(|_| {
                    ClientError::NotAllowed(format!(
                        "{p:?} in `{field}` is neither someone in the org nor an email address"
                    ))
                })
        })
        .collect()
}

impl Composed {
    /// The input Mail's `mail.send` and `draft.save` take, as `id`.
    fn input(&self, id: ObjectId) -> Result<Value> {
        let mut input = json!({
            "id": id.to_string(),
            "subject": self.subject,
            "to": principals(&self.to, "to")?,
            "cc": principals(&self.cc, "cc")?,
            "bcc": principals(&self.bcc, "bcc")?,
        });
        let ids = [
            ("from", &self.from),
            ("reply_to", &self.reply_to),
            ("forwarded", &self.forwarded),
        ];
        for (field, value) in ids {
            if let Some(value) = value {
                input[field] = json!(parse_id(value)?.to_string());
            }
        }
        if let Some(body) = &self.body {
            input["body"] = body.clone();
        }
        if let Some(importance) = &self.importance {
            input["importance"] = json!(importance);
        }
        if let Some(at) = &self.respond_by {
            input["respond_by"] = json!(time_of(at)?);
        }
        if self.approval {
            input["approval"] = json!(true);
        }
        if self.note {
            input["note"] = json!(true);
        }
        if !self.attachments.is_empty() {
            if self.attachments.len() > crate::chat::MAX_ATTACHMENTS {
                return Err(ClientError::NotAllowed(format!(
                    "mail attaches at most {} files",
                    crate::chat::MAX_ATTACHMENTS
                )));
            }
            let files = self
                .attachments
                .iter()
                .map(|f| parse_id(f).map(|id| json!(id.to_string())))
                .collect::<Result<Vec<_>>>()?;
            input["attachments"] = Value::Array(files);
        }
        Ok(input)
    }
}

/// The id of a draft or of mail being sent: the one given, or a new one.
fn id_or_new(id: Option<&str>) -> Result<ObjectId> {
    id.map_or_else(|| Ok(ObjectId::generate()), parse_id)
}

/// A folder or a label, as Mail's actions name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MailTagKind {
    /// A folder, where items are filed.
    Folder,
    /// A label, put on items.
    Label,
}

impl MailTagKind {
    const fn prefix(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Label => "label",
        }
    }
}

impl crate::client::Account {
    /// The Mail container's id, which orders actions on what the user keeps there: as held,
    /// or as the directory names it, for every member, before its snapshot is in (decision
    /// 0184).
    async fn mail_container(&self) -> Result<ObjectId> {
        self.handle
            .call(|shared| {
                shared.with_store(|s| {
                    let kind = builtin::mail_container();
                    if let Some(held) = s.objects_of_type(kind.as_str())?.first() {
                        return Ok(held.id);
                    }
                    s.directory()?
                        .and_then(|d| {
                            d.navigation
                                .into_iter()
                                .find(|e| e.type_name == kind.as_str())
                                .and_then(|e| e.id.parse().ok())
                        })
                        .ok_or_else(|| ClientError::NotAllowed("Mail is not synced yet".into()))
                })
            })
            .await
    }

    /// Makes the user's own mailbox, if it is new: what opening Mail does.
    ///
    /// # Errors
    /// If the outbox cannot be written.
    pub async fn open_mailbox(&self) -> Result<()> {
        self.enqueue_replacing(
            act(ObjectId::generate(), "mailbox.open", json!({})),
            |op| matches!(op, Op::Act { app, name, .. } if app == APP && name == "mailbox.open"),
        )
        .await
        .map(drop)
    }

    /// Sends mail, as draft `id` if it was one, which it clears, or as new. Returns the item's
    /// id, which it has at once: it shows as pending until Mail has sent it.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if an id or time in it is not valid; or if the outbox
    /// cannot be written. Mail refuses mail it cannot send, which the item then shows.
    pub async fn send_mail(&self, id: Option<&str>, mail: &Composed) -> Result<String> {
        let id = id_or_new(id)?;
        let input = mail.input(id)?;
        let key = id.to_string();
        self.enqueue_replacing(act(id, "mail.send", input), move |op| {
            same_action(op, &["draft.save", "draft.clear"], "id", &key)
        })
        .await?;
        Ok(id.to_string())
    }

    /// Keeps draft `id`, or a new one, on every device the user uses; with `send_at`, an RFC
    /// 3339 time, schedules it to be sent then by the server. Saving again replaces a save not
    /// yet sent. Returns the draft's id.
    ///
    /// # Errors
    /// As [`Account::send_mail`].
    pub async fn save_mail_draft(
        &self,
        id: Option<&str>,
        mail: &Composed,
        send_at: Option<&str>,
    ) -> Result<String> {
        let id = id_or_new(id)?;
        let mut input = mail.input(id)?;
        if let Some(at) = send_at {
            input["send_at"] = json!(time_of(at)?);
        }
        let container = self.mail_container().await?;
        let key = id.to_string();
        self.enqueue_replacing(act(container, "draft.save", input), move |op| {
            same_action(op, &["draft.save", "draft.clear"], "id", &key)
        })
        .await?;
        Ok(id.to_string())
    }

    /// Drops a draft, and anything it was scheduled to send.
    ///
    /// # Errors
    /// If `id` is not valid or the outbox cannot be written.
    pub async fn clear_mail_draft(&self, id: &str) -> Result<()> {
        let id = parse_id(id)?;
        let container = self.mail_container().await?;
        let key = id.to_string();
        self.enqueue_replacing(
            act(container, "draft.clear", json!({ "id": key })),
            move |op| same_action(op, &["draft.save", "draft.clear"], "id", &key),
        )
        .await
        .map(drop)
    }

    /// Marks items read, which tells their senders once, or unread again. A mark on an item not
    /// yet sent is replaced. Marking an item read also reads the user's notifications about
    /// it (decision 0145); marking it unread again leaves them read.
    ///
    /// # Errors
    /// If an id is not valid, the store cannot be read, or the outbox cannot be written.
    pub async fn mark_mail_read(&self, items: &[String], read: bool) -> Result<()> {
        let name = if read { "mail.read" } else { "mail.unread" };
        let mut ids = Vec::new();
        for item in items {
            let id = parse_id(item)?;
            let key = id.to_string();
            self.enqueue_replacing(act(id, name, json!({ "item": key })), move |op| {
                same_action(op, &["mail.read", "mail.unread"], "item", &key)
            })
            .await?;
            ids.push(id);
        }
        if read && !ids.is_empty() {
            self.read_notifications_where(move |on| {
                ids.iter().any(|id| on.id == *id || on.path.contains(id))
            })
            .await?;
        }
        Ok(())
    }

    /// Stars an item for the user, or no longer.
    ///
    /// # Errors
    /// If `item` is not valid or the outbox cannot be written.
    pub async fn star_mail(&self, item: &str, on: bool) -> Result<()> {
        let id = parse_id(item)?;
        let name = if on { "mail.flag" } else { "mail.unflag" };
        self.enqueue(act(id, name, json!({ "item": id.to_string() })))
            .await
            .map(drop)
    }

    /// Files items in one of the user's mailboxes: `inbox`, `archive` or a folder's id.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn file_mail(&self, items: &[String], mailbox: &str, folder: &str) -> Result<()> {
        let mailbox = parse_id(mailbox)?;
        for item in items {
            let id = parse_id(item)?;
            self.enqueue(act(
                id,
                "mail.file",
                json!({ "item": id.to_string(), "mailbox": mailbox.to_string(), "folder": folder }),
            ))
            .await?;
        }
        Ok(())
    }

    /// Puts one of the user's labels on an item, or takes it off.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn label_mail(&self, item: &str, label: &str, on: bool) -> Result<()> {
        let id = parse_id(item)?;
        let label = parse_id(label)?;
        let name = if on { "mail.label" } else { "mail.unlabel" };
        self.enqueue(act(
            id,
            name,
            json!({ "item": id.to_string(), "label": label.to_string() }),
        ))
        .await
        .map(drop)
    }

    /// Makes one of the user's folders or labels, or renames it. Returns its id.
    ///
    /// # Errors
    /// If `id` is not valid or the outbox cannot be written.
    pub async fn save_mail_tag(
        &self,
        kind: MailTagKind,
        id: Option<&str>,
        name: &str,
    ) -> Result<String> {
        let id = id_or_new(id)?;
        let container = self.mail_container().await?;
        self.enqueue(act(
            container,
            &format!("{}.save", kind.prefix()),
            json!({ "id": id.to_string(), "name": name }),
        ))
        .await?;
        Ok(id.to_string())
    }

    /// Deletes one of the user's folders, whose items show in the Archive, or labels.
    ///
    /// # Errors
    /// If `id` is not valid or the outbox cannot be written.
    pub async fn delete_mail_tag(&self, kind: MailTagKind, id: &str) -> Result<()> {
        let id = parse_id(id)?;
        let container = self.mail_container().await?;
        self.enqueue(act(
            container,
            &format!("{}.delete", kind.prefix()),
            json!({ "id": id.to_string() }),
        ))
        .await
        .map(drop)
    }

    /// Approves or declines an item that asks for it. It is final.
    ///
    /// # Errors
    /// If `item` is not valid or the outbox cannot be written.
    pub async fn decide_mail(&self, item: &str, approve: bool) -> Result<()> {
        let id = parse_id(item)?;
        let name = if approve {
            "mail.approve"
        } else {
            "mail.decline"
        };
        self.enqueue(act(id, name, json!({ "item": id.to_string() })))
            .await
            .map(drop)
    }

    /// Claims an item in a role mailbox, or lets it go.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn claim_mail(&self, item: &str, mailbox: &str, on: bool) -> Result<()> {
        let id = parse_id(item)?;
        let mailbox = parse_id(mailbox)?;
        let name = if on { "mail.claim" } else { "mail.release" };
        self.enqueue(act(
            id,
            name,
            json!({ "item": id.to_string(), "mailbox": mailbox.to_string() }),
        ))
        .await
        .map(drop)
    }

    /// Sets a ticket's status, priority, or both (decision 0103). `conversation` is its first
    /// item, which holds it.
    ///
    /// # Errors
    /// If an id is not valid, neither is given, or the outbox cannot be written.
    pub async fn set_ticket(
        &self,
        conversation: &str,
        mailbox: &str,
        status: Option<&str>,
        priority: Option<&str>,
    ) -> Result<()> {
        let id = parse_id(conversation)?;
        let mailbox = parse_id(mailbox)?;
        if status.is_none() && priority.is_none() {
            return Err(ClientError::NotAllowed(
                "give a status, a priority, or both".into(),
            ));
        }
        let mut input = json!({ "item": id.to_string(), "mailbox": mailbox.to_string() });
        if let Some(status) = status {
            input["status"] = json!(status);
        }
        if let Some(priority) = priority {
            input["priority"] = json!(priority);
        }
        self.enqueue(act(id, "ticket.set", input)).await.map(drop)
    }

    /// Says a ticket reports `issue`, or no longer does (decision 0106). `conversation` is its
    /// first item, which holds it. Mail refuses an issue the user cannot view.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn link_ticket_issue(
        &self,
        conversation: &str,
        mailbox: &str,
        issue: &str,
        linked: bool,
    ) -> Result<()> {
        let id = parse_id(conversation)?;
        let mailbox = parse_id(mailbox)?;
        let issue = parse_id(issue)?;
        let name = if linked {
            "ticket.link"
        } else {
            "ticket.unlink"
        };
        self.enqueue(act(
            id,
            name,
            json!({ "item": id.to_string(), "mailbox": mailbox.to_string(), "issue": issue.to_string() }),
        ))
        .await
        .map(drop)
    }

    /// Marks the item the user claimed in a role mailbox done, or not.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn mail_done(&self, item: &str, mailbox: &str, done: bool) -> Result<()> {
        let id = parse_id(item)?;
        let mailbox = parse_id(mailbox)?;
        self.enqueue(act(
            id,
            "mail.done",
            json!({ "item": id.to_string(), "mailbox": mailbox.to_string(), "done": done }),
        ))
        .await
        .map(drop)
    }

    /// Adds a delegate to the user's own mailbox, or removes one; a delegate may remove
    /// themselves from someone else's.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn set_mail_delegate(&self, mailbox: &str, delegate: &str, on: bool) -> Result<()> {
        let mailbox = parse_id(mailbox)?;
        // One principal, as Mail's `delegate.add` and `delegate.remove` take it.
        let delegate = delegate
            .parse::<PrincipalId>()
            .map_err(|_| ClientError::NotAllowed(format!("{delegate:?} is not a principal")))?
            .to_string();
        let name = if on {
            "delegate.add"
        } else {
            "delegate.remove"
        };
        self.enqueue(act(
            mailbox,
            name,
            json!({ "mailbox": mailbox.to_string(), "delegate": delegate }),
        ))
        .await
        .map(drop)
    }

    /// Sets the user's signature in one of their mailboxes, or with none, clears it.
    ///
    /// # Errors
    /// If `mailbox` is not valid or the outbox cannot be written.
    pub async fn set_mail_signature(&self, mailbox: &str, body: Option<Value>) -> Result<()> {
        let mailbox = parse_id(mailbox)?.to_string();
        let container = self.mail_container().await?;
        let op = match body {
            Some(body) => act(
                container,
                "signature.save",
                json!({ "mailbox": mailbox, "body": body }),
            ),
            None => act(container, "signature.clear", json!({ "mailbox": mailbox })),
        };
        self.enqueue(op).await.map(drop)
    }

    /// Makes one of the user's templates, or changes it. Returns its id.
    ///
    /// # Errors
    /// If `id` is not valid or the outbox cannot be written.
    pub async fn save_mail_template(
        &self,
        id: Option<&str>,
        name: &str,
        subject: Option<&str>,
        body: Option<Value>,
    ) -> Result<String> {
        let id = id_or_new(id)?;
        let container = self.mail_container().await?;
        let mut input = json!({ "id": id.to_string(), "name": name });
        if let Some(subject) = subject {
            input["subject"] = json!(subject);
        }
        if let Some(body) = body {
            input["body"] = body;
        }
        self.enqueue(act(container, "template.save", input)).await?;
        Ok(id.to_string())
    }

    /// Deletes one of the user's templates.
    ///
    /// # Errors
    /// If `id` is not valid or the outbox cannot be written.
    pub async fn delete_mail_template(&self, id: &str) -> Result<()> {
        let id = parse_id(id)?;
        let container = self.mail_container().await?;
        self.enqueue(act(
            container,
            "template.delete",
            json!({ "id": id.to_string() }),
        ))
        .await
        .map(drop)
    }

    /// Makes one of the user's filing rules, or changes it; one with no id is new, and runs
    /// after those made before it. Returns its id.
    ///
    /// # Errors
    /// If an id in it is not valid or the outbox cannot be written.
    pub async fn save_mail_rule(&self, rule: &MailRule) -> Result<String> {
        let id = id_or_new((!rule.id.is_empty()).then_some(rule.id.as_str()))?;
        let container = self.mail_container().await?;
        let mut input = json!({ "id": id.to_string(), "from": principals(&rule.from, "from")? });
        if let Some(subject) = &rule.subject {
            input["subject"] = json!(subject);
        }
        if let Some(mailbox) = &rule.mailbox {
            input["mailbox"] = json!(parse_id(mailbox)?.to_string());
        }
        if let Some(folder) = &rule.folder {
            input["folder"] = json!(folder);
        }
        if let Some(label) = &rule.label {
            input["label"] = json!(label);
        }
        if rule.star {
            input["star"] = json!(true);
        }
        if rule.read {
            input["read"] = json!(true);
        }
        self.enqueue(act(container, "rule.save", input)).await?;
        Ok(id.to_string())
    }

    /// Deletes one of the user's filing rules.
    ///
    /// # Errors
    /// If `id` is not valid or the outbox cannot be written.
    pub async fn delete_mail_rule(&self, id: &str) -> Result<()> {
        let id = parse_id(id)?;
        let container = self.mail_container().await?;
        self.enqueue(act(
            container,
            "rule.delete",
            json!({ "id": id.to_string() }),
        ))
        .await
        .map(drop)
    }

    /// Sets the user's out-of-office reply, or with none, ends it.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if a time is not valid; or if the outbox cannot be written.
    pub async fn set_mail_away(&self, away: Option<&MailAway>) -> Result<()> {
        let container = self.mail_container().await?;
        let op = match away {
            Some(away) => {
                let mut input = json!({
                    "starts": time_of(&away.starts)?,
                    "ends": time_of(&away.ends)?,
                    "subject": away.subject,
                });
                if let Some(body) = &away.body {
                    input["body"] = body.clone();
                }
                act(container, "away.set", input)
            }
            None => act(container, "away.clear", json!({})),
        };
        self.enqueue(op).await.map(drop)
    }

    /// Lets mail held in quarantine through, for everyone it reached (decision 0100).
    ///
    /// # Errors
    /// If the id is not valid or the outbox cannot be written.
    pub async fn release_held_mail(&self, item: &str) -> Result<()> {
        let id = parse_id(item)?;
        self.enqueue(act(id, "held.release", json!({ "item": id.to_string() })))
            .await
            .map(drop)
    }

    /// Deletes mail held in quarantine, for everyone it reached (decision 0100).
    ///
    /// # Errors
    /// If the id is not valid or the outbox cannot be written.
    pub async fn delete_held_mail(&self, item: &str) -> Result<()> {
        let id = parse_id(item)?;
        self.enqueue(act(id, "held.delete", json!({ "item": id.to_string() })))
            .await
            .map(drop)
    }

    /// Whether remote images in mail from `domain` load without asking (decision 0100).
    ///
    /// # Errors
    /// If the outbox cannot be written.
    pub async fn set_mail_images(&self, domain: &str, always: bool) -> Result<()> {
        let container = self.mail_container().await?;
        let name = if always {
            "images.always"
        } else {
            "images.ask"
        };
        self.enqueue(act(
            container,
            name,
            json!({ "domain": domain.trim().to_ascii_lowercase() }),
        ))
        .await
        .map(drop)
    }

    /// The sanitised HTML of an item from outside, if it has any (decision 0098): read from the
    /// encrypted cache, downloaded into it first if this device does not hold it.
    ///
    /// # Errors
    /// [`ClientError::Network`] if it is not cached and the device is offline;
    /// [`ClientError::Refused`] if the user cannot view the item, or the HTML is too large.
    pub async fn mail_html(&self, item: &str) -> Result<Option<String>> {
        let id = parse_id(item)?;
        let file = self
            .handle
            .call(move |shared| {
                shared.with_store(|s| {
                    Ok(s.object(id)?
                        .and_then(|o| text(&o.body, "html"))
                        .and_then(|f| f.parse::<ObjectId>().ok()))
                })
            })
            .await?;
        let Some(file) = file else {
            return Ok(None);
        };
        let file = file.to_string();
        let opened = self
            .open_file(&file, None, crate::cache::Rendition::Content)
            .await?;
        if opened.size > MAX_HTML {
            return Err(ClientError::Refused(format!(
                "this mail's HTML is {} bytes, more than {MAX_HTML} are shown",
                opened.size
            )));
        }
        let bytes = self
            .read_file(
                &file,
                Some(opened.version),
                crate::cache::Rendition::Content,
                0..opened.size,
            )
            .await?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    /// A remote image that an item from outside names, fetched by the server for the user
    /// (decision 0098), with its media type. Nothing is kept: each time asks the server.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the item does not
    /// name the image, or the server would not fetch it.
    pub async fn mail_image(&self, item: &str, url: &str) -> Result<(Vec<u8>, String)> {
        let id = parse_id(item)?;
        let url = url.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let session = shared.session_online()?;
                let previews = session
                    .previews_request()
                    .send()
                    .promise
                    .await?
                    .get()?
                    .get_previews()?;
                let mut request = previews.mail_image_request();
                request.get().set_item(id.as_uuid().as_bytes());
                request.get().set_url(url.as_str());
                let response = request.send().promise.await?;
                let response = response.get()?;
                let media_type = response
                    .get_media_type()?
                    .to_string()
                    .map_err(|e| ClientError::Protocol(e.to_string()))?;
                Ok((response.get_image()?.to_vec(), media_type))
            })
            .await
    }

    /// Forwards the user's mail to people, groups and outside addresses, or with none, no
    /// longer.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if a recipient is neither someone in the org nor an email
    /// address; or if the outbox cannot be written.
    pub async fn set_mail_forwarding(&self, to: &[String]) -> Result<()> {
        let container = self.mail_container().await?;
        let op = if to.is_empty() {
            act(container, "forwarding.clear", json!({}))
        } else {
            act(
                container,
                "forwarding.set",
                json!({ "to": principals(to, "to")? }),
            )
        };
        self.enqueue(op).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn the_gateways_checks_are_read() {
        let checks = read_checks(
            "mx.acme.example; spf=softfail smtp.mailfrom=a.example; dkim=fail header.d=a.example; \
             dkim=pass header.d=b.example; dmarc=none header.from=a.example; score=6.5 \
             SPF_SOFTFAIL=1.5 HTML_ONLY=1.0; scan=clean",
        );
        assert_eq!(
            (
                checks.spf.as_str(),
                checks.dkim.as_str(),
                checks.dmarc.as_str()
            ),
            ("fail", "pass", "none")
        );
        assert_eq!(checks.score, Some(6.5));
        assert!(!checks.failed);
        let failed = read_checks("checks=failed; scan=clean");
        assert!(failed.failed);
        assert_eq!(failed.spf, "none");
        assert_eq!(failed.score, None);
        assert!(!failed.relayed && !checks.relayed);
        // A notice made from the relay's signed report (decision 0102).
        assert!(read_checks("relay=mailgun; signature=pass").relayed);
        assert!(!read_checks("relay=mailgun; signature=fail").relayed);
    }

    #[test]
    fn a_snippet_is_the_start_of_the_text_on_one_line() {
        let body = json!({ "type": "doc", "content": [
            { "type": "paragraph", "content": [{ "type": "text", "text": "Hi  Sam," }] },
            { "type": "paragraph", "content": [{ "type": "text", "text": "Thanks for the walkthrough." }] }
        ] });
        assert_eq!(snippet(Some(&body)), "Hi Sam, Thanks for the walkthrough.");
        assert_eq!(snippet(None), "");
        let long = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
            { "type": "text", "text": "word ".repeat(100) }
        ] }] });
        assert_eq!(snippet(Some(&long)).chars().count(), SNIPPET_CHARS);
    }

    #[test]
    fn folders_read_as_the_ui_writes_them() {
        let folder: MailFolder = serde_json::from_str(r#"{"kind":"inbox"}"#).unwrap();
        assert_eq!(folder, MailFolder::Inbox);
        let folder: MailFolder = serde_json::from_str(r#"{"kind":"folder","id":"x"}"#).unwrap();
        assert_eq!(folder, MailFolder::Folder { id: "x".into() });
    }

    #[test]
    fn composed_mail_is_checked_and_named_as_mail_takes_it() {
        let ada = PrincipalId::generate().to_string();
        let mail = Composed {
            subject: "Hello".into(),
            to: vec![ada.clone()],
            respond_by: Some("2030-01-01T10:00:00+01:00".into()),
            approval: true,
            ..Composed::default()
        };
        let id = ObjectId::generate();
        let input = mail.input(id).unwrap();
        assert_eq!(input["to"], json!([ada]));
        assert_eq!(input["respond_by"], json!("2030-01-01T09:00:00Z"));
        assert_eq!(input["approval"], json!(true));
        assert!(input.get("from").is_none());
        let bad = Composed {
            to: vec!["nobody".into()],
            ..Composed::default()
        };
        assert!(bad.input(id).is_err());
    }

    /// An item from `from` to `to`, asking for a response by `by` if given.
    fn held(from: &str, to: &str, by: Option<&str>, auto: bool) -> Held {
        let mut body = json!({ "from": from, "to": [to] });
        if let Some(by) = by {
            body["respond_by"] = json!(by);
        }
        if auto {
            body["auto"] = json!("away");
        }
        Held {
            id: ObjectId::generate(),
            conversation: "c".into(),
            author: PrincipalId::generate(),
            body,
            at: String::new(),
            read: true,
            starred: false,
            labels: BTreeSet::new(),
            filed: BTreeMap::new(),
            decisions: Vec::new(),
            claims: Vec::new(),
            tickets: Vec::new(),
            receipts: Vec::new(),
            pending: false,
            refused: None,
            outside: None,
            delivery: Vec::new(),
        }
    }

    #[test]
    fn a_response_is_owed_until_the_other_side_writes() {
        let (me, them, team) = ("me", "them", "team");
        let none = BTreeSet::new();
        let by = Some("2026-11-20T17:00:00Z");
        let asked = held(them, me, by, false);
        let away = held(me, them, None, true);
        let answer = held(me, them, None, false);
        let thanks = held(them, me, None, false);

        // Asked of me: waiting on me, an automatic reply notwithstanding, until I answer.
        assert_eq!(waiting(&[&asked], me, &none), (by.map(str::to_owned), None));
        assert_eq!(
            waiting(&[&asked, &away], me, &none),
            (by.map(str::to_owned), None)
        );
        assert_eq!(waiting(&[&asked, &answer], me, &none), (None, None));
        // Seen from their side, it waits on others until I answer.
        assert_eq!(
            waiting(&[&asked], them, &none),
            (None, by.map(str::to_owned))
        );
        assert_eq!(
            waiting(&[&asked, &away], them, &none),
            (None, by.map(str::to_owned))
        );
        assert_eq!(
            waiting(&[&asked, &answer, &thanks], them, &none),
            (None, None)
        );
        // Asked of a group I am in reaches me; nobody else's mail waits on me.
        let of_team = held(them, team, by, false);
        assert_eq!(
            waiting(&[&of_team], me, &BTreeSet::from([team])),
            (by.map(str::to_owned), None)
        );
        assert_eq!(waiting(&[&of_team], me, &none), (None, None));
        // The latest request decides: a new one after an answer is owed again.
        let again = held(them, me, Some("2026-11-27T17:00:00Z"), false);
        assert_eq!(
            waiting(&[&asked, &answer, &again], me, &none).0.as_deref(),
            Some("2026-11-27T17:00:00Z")
        );
    }
}
