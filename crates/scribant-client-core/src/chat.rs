//! Chat's views and actions in the client (spec 8.2, 9.2, decision 0054).
//!
//! A conversation, a channel or a direct conversation, is a container of messages, and a
//! message is a container of its replies. The client holds a conversation's newest messages
//! from its sync window, and the older ones it has read back. These views put the messages
//! together with their replies, reactions and pins, and show the user's actions in the outbox
//! that are not final as Chat will apply them: a message posted, edited or deleted, a
//! reaction, a pin. They also show what the user keeps for later (decision 0056): their draft
//! in a conversation or thread, which follows them across devices and may be scheduled to
//! send, and their reminders on messages.

use std::collections::BTreeSet;

use scribant_model::{Annotation, Object, ObjectId, PrincipalId, State, builtin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use scribant_proto::convert;

use crate::attachments::{AttachmentView, unresolved};
use crate::client::parse_id;
use crate::error::{ClientError, Result};
use crate::mutation::{Op, Outcome};
use crate::outbox::{Entry, refusal, rfc3339};
use crate::store::{HistoryPage, LocalStore, id_bytes};
use crate::view::{Change, Refusal};

/// The Chat app's id, as actions name it.
pub const APP: &str = builtin::CHAT_APP;

/// A new id for an object the user makes through an app, such as a channel or a direct
/// conversation, so it can be shown at once, still pending: a `UUIDv7`, as the store takes from
/// a client (decision 0010).
#[must_use]
pub fn new_id() -> String {
    ObjectId::generate().to_string()
}

/// The conversation the server answered `direct.open` with, when it is not the one the client
/// chose: the people already had one (spec 8.2), which may have been made a moment before on
/// another device. Returns the id chosen and theirs.
pub(crate) fn opened_elsewhere(op: &Op, outcome: &Outcome) -> Option<(ObjectId, ObjectId)> {
    let (
        Op::Act {
            app, name, input, ..
        },
        Outcome::Acted {
            data: Some(data), ..
        },
    ) = (op, outcome)
    else {
        return None;
    };
    if app != APP || name != "direct.open" {
        return None;
    }
    let chosen: ObjectId = input.get("id")?.as_str()?.parse().ok()?;
    let theirs: ObjectId = data
        .get("conversation")?
        .get("id")?
        .as_str()?
        .parse()
        .ok()?;
    (chosen != theirs).then_some((chosen, theirs))
}

/// One message, as a conversation or thread shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts the UI shows about a message, not one state"
)]
pub struct MessageView {
    /// Its id.
    pub id: String,
    /// The conversation it is in, or for a reply, the message it answers.
    pub parent: String,
    /// Who wrote it, or for a notice, who made it happen.
    pub author: String,
    /// When it was posted.
    pub created_at: String,
    /// The version the server last sent; 0 while it is being posted. An edit or delete is
    /// based on it.
    #[ts(type = "number")]
    pub version: u64,
    /// Whether it was changed after it was posted.
    pub edited: bool,
    /// Its body, as rich text; none for a notice.
    #[ts(type = "Record<string, unknown> | null")]
    pub body: Option<Value>,
    /// The files it attaches, in order (decision 0076).
    pub attachments: Vec<AttachmentView>,
    /// For a reply, whether it was also posted to the conversation.
    pub also_in_channel: bool,
    /// For a system notice, what happened: `joined`, `renamed`, and so on.
    pub notice: Option<String>,
    /// For a notice, the person or group it is about, such as who was added.
    pub notice_subject: Option<String>,
    /// For a notice, its text, such as a new name.
    pub notice_text: Option<String>,
    /// How many replies it has.
    pub replies: u32,
    /// When the last reply was posted.
    pub last_reply_at: Option<String>,
    /// Who has replied, first to reply first.
    pub repliers: Vec<String>,
    /// How many of its replies are about the user and unread: their unread notifications on
    /// replies after the conversation's read mark, which opening the thread reads.
    pub thread_mentions: u32,
    /// Its reactions, by emoji, in the order each was first used.
    pub reactions: Vec<ReactionView>,
    /// Whether it is pinned in its conversation.
    pub pinned: bool,
    /// Whether one of the user's actions on it is not final yet.
    pub pending: bool,
    /// For a message the user posted that Chat refused, why, and the change in the outbox,
    /// which the user may discard.
    pub refused: Option<RefusedPost>,
    /// When the user asked to be reminded of it, if they did.
    pub reminder: Option<String>,
    /// Whether the user saved it.
    pub saved: bool,
}

/// The user's draft in a conversation or thread (decision 0056).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DraftView {
    /// What they wrote, as rich text.
    #[ts(type = "Record<string, unknown>")]
    pub body: Value,
    /// The files it attaches (decision 0076).
    pub attachments: Vec<AttachmentView>,
    /// When it is to be sent, if it is scheduled.
    pub send_at: Option<String>,
    /// The id of the message it is sent as, if it is scheduled.
    pub send_id: Option<String>,
    /// Whether the user's last change to it has not reached the server yet.
    pub pending: bool,
}

/// A message Chat refused to post (decision 0054).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RefusedPost {
    /// The change in the outbox.
    pub change: String,
    /// Why.
    pub refusal: Refusal,
}

/// One emoji's reactions on a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReactionView {
    /// The emoji.
    pub emoji: String,
    /// Who reacted with it, first first.
    pub people: Vec<String>,
    /// Whether the user is one of them.
    pub mine: bool,
}

/// A conversation's messages, oldest first, with replies posted to it too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConversationView {
    /// The messages.
    pub messages: Vec<MessageView>,
    /// Whether the client holds the conversation back to its first message, and all of it
    /// is shown. Until then, older messages are shown with a larger window, or read back with
    /// `loadOlder`.
    pub at_start: bool,
    /// Whether the client holds older messages than these: a larger window shows them without
    /// asking the server (decision 0089).
    pub older_held: bool,
    /// The user's draft here, if they have one.
    pub draft: Option<DraftView>,
}

/// A thread: a message and its replies, oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ThreadView {
    /// The message replied to; none if it is gone or was never seen.
    pub root: Option<MessageView>,
    /// Its replies.
    pub replies: Vec<MessageView>,
    /// The user's draft of a reply, if they have one.
    pub draft: Option<DraftView>,
}

/// A message the user keeps for later, with where it is: what Chat's Saved lists, and a
/// conversation's pins (decision 0056).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeptMessage {
    /// The message, as a conversation shows it.
    pub message: MessageView,
    /// The conversation it is in.
    pub conversation: String,
    /// For a reply, the message whose thread it is in.
    pub thread: Option<String>,
}

/// What the user keeps for later across Chat: the messages they set reminders on, soonest
/// first, and those they saved, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SavedMessages {
    /// The messages with a reminder, soonest first.
    pub reminders: Vec<KeptMessage>,
    /// The saved messages, newest first.
    pub saved: Vec<KeptMessage>,
}

/// An action of the user's to Chat that is not final yet, or a post that was refused.
pub(crate) struct Pending<'a> {
    pub(crate) change: &'a Entry,
    pub(crate) name: &'a str,
    pub(crate) input: &'a Value,
    pub(crate) refused: bool,
}

impl Pending<'_> {
    /// The id an input names at `field`.
    pub(crate) fn id(&self, field: &str) -> Option<ObjectId> {
        self.input.get(field)?.as_str()?.parse().ok()
    }
}

/// The user's actions to Chat that are not final, in the order made: those still waiting,
/// and those done that the client has not caught up to. A refused post is kept, so the user
/// sees it and may discard it; other refused actions show in the outbox alone.
pub(crate) fn pending(entries: &[Entry]) -> Vec<Pending<'_>> {
    pending_of(entries, APP, "message.post")
}

/// The user's actions to `app` that are not final, in the order made. A refused `kept`
/// action stays, for the user to see and discard; other refused actions show in the outbox
/// alone.
pub(crate) fn pending_of<'a>(entries: &'a [Entry], app_id: &str, kept: &str) -> Vec<Pending<'a>> {
    entries
        .iter()
        .filter_map(|change| {
            let Op::Act {
                app, name, input, ..
            } = &change.mutation.op
            else {
                return None;
            };
            if app != app_id {
                return None;
            }
            let refused = change.outcome.as_ref().is_some_and(|o| !o.is_committed());
            if refused && name != kept {
                return None;
            }
            Some(Pending {
                change,
                name,
                input,
                refused,
            })
        })
        .collect()
}

/// A message as the server sent it, without its replies or annotations.
fn message(object: &Object) -> MessageView {
    let body = &object.body;
    let text = |field: &str| body.get(field).and_then(Value::as_str).map(str::to_owned);
    MessageView {
        id: object.id.to_string(),
        parent: object.parent.map(|p| p.to_string()).unwrap_or_default(),
        author: object.created_by.to_string(),
        created_at: rfc3339(object.created_at),
        version: object.version,
        edited: object.version > 1,
        body: body.get("body").filter(|b| !b.is_null()).cloned(),
        attachments: unresolved(body),
        also_in_channel: body
            .get("also_in_channel")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        notice: text("notice"),
        notice_subject: text("notice_subject"),
        notice_text: text("notice_text"),
        replies: 0,
        last_reply_at: None,
        repliers: Vec::new(),
        thread_mentions: 0,
        reactions: Vec::new(),
        pinned: false,
        pending: false,
        refused: None,
        reminder: None,
        saved: false,
    }
}

/// A message the user is posting, as Chat will make it.
fn posting(p: &Pending<'_>, user: PrincipalId, id: ObjectId, parent: ObjectId) -> MessageView {
    MessageView {
        id: id.to_string(),
        parent: parent.to_string(),
        author: user.to_string(),
        created_at: rfc3339(p.change.created_at),
        version: 0,
        edited: false,
        body: p.input.get("body").cloned(),
        attachments: unresolved(p.input),
        also_in_channel: p
            .input
            .get("also_in_channel")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        notice: None,
        notice_subject: None,
        notice_text: None,
        replies: 0,
        last_reply_at: None,
        repliers: Vec::new(),
        thread_mentions: 0,
        reactions: Vec::new(),
        pinned: false,
        pending: !p.refused,
        refused: p.refused.then(|| RefusedPost {
            change: p.change.mutation.id.to_string(),
            refusal: p.change.outcome.as_ref().map_or(Refusal::NotFound, refusal),
        }),
        reminder: None,
        saved: false,
    }
}

impl LocalStore {
    /// A conversation's messages, every one held, with the user's actions not yet final shown
    /// (decision 0054).
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn conversation_view(
        &self,
        conversation: ObjectId,
        user: PrincipalId,
    ) -> Result<ConversationView> {
        self.conversation_window(conversation, user, None, None)
    }

    /// A conversation's newest messages, with the user's actions not yet final shown
    /// (decision 0054): at most `newest` of them, and back to `through` when the client holds
    /// it, or every one held without `newest`. A window keeps a long conversation as quick
    /// to show as a short one, however much of it the client holds (decision 0089).
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn conversation_window(
        &self,
        conversation: ObjectId,
        user: PrincipalId,
        newest: Option<usize>,
        through: Option<ObjectId>,
    ) -> Result<ConversationView> {
        let entries = self.outbox()?;
        let pending = pending(&entries);
        let about = self.mentions_in(conversation, user, &pending)?;
        let kind = builtin::chat_message();
        let mut messages = self.newest_children(
            conversation,
            kind.as_str(),
            newest.unwrap_or(usize::MAX),
            None,
        )?;
        if let (Some(newest), Some(through)) = (newest, through)
            && messages.len() == newest
            && messages.last().is_some_and(|m| m.id > through)
            && self.object(through)?.is_some_and(|o| {
                o.parent == Some(conversation) && o.type_ref.name == kind && o.state == State::Live
            })
        {
            messages =
                self.newest_children(conversation, kind.as_str(), usize::MAX, Some(through))?;
        }
        messages.reverse();
        let since = messages.first().map(|m| m.id);
        let older_held = match since {
            Some(since) => self.holds_older_child(conversation, kind.as_str(), since)?,
            None => false,
        };
        let mut shown = Vec::new();
        for object in &messages {
            let mut view = self.with_thread(object, user, &pending, &about)?;
            apply_pending(&mut view, &pending, user);
            shown.push(view);
        }
        // A reply posted to the conversation too shows there, after its own time, when its
        // message is a live one held.
        if let Some(since) = since {
            for reply in self.deeper_since(conversation, kind.as_str(), since)? {
                if let Some(parent) = reply.parent
                    && self.object(parent)?.is_some_and(|m| {
                        m.parent == Some(conversation)
                            && m.type_ref.name == kind
                            && m.state == State::Live
                    })
                {
                    shown.push(self.dressed(&reply, user, &pending)?);
                }
            }
        }
        for p in &pending {
            if p.name != "message.post" {
                continue;
            }
            let (Some(id), Some(parent)) = (p.id("id"), p.id("conversation")) else {
                continue;
            };
            let also = p.input.get("also_in_channel") == Some(&Value::Bool(true));
            if (parent == conversation || also && self.parent_of(parent)? == Some(conversation))
                && self.object(id)?.is_none()
            {
                shown.push(posting(p, user, id, parent));
            }
        }
        shown.retain(|m| !deleting(&pending, &m.id));
        shown.sort_by(|a, b| a.id.cmp(&b.id));
        shown.dedup_by(|a, b| a.id == b.id);
        for m in &mut shown {
            self.resolve_attachments(&mut m.attachments)?;
        }
        Ok(ConversationView {
            messages: shown,
            at_start: !older_held && self.history_complete(conversation)?,
            older_held,
            draft: self.draft_on(conversation, user, &pending)?,
        })
    }

    /// A message and its replies, with the user's actions not yet final shown.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn thread_view(&self, root: ObjectId, user: PrincipalId) -> Result<ThreadView> {
        let entries = self.outbox()?;
        let pending = pending(&entries);
        let root_view = match self.object(root)? {
            Some(object) if object.state == State::Live => {
                let about = match object.parent {
                    Some(conversation) => self.mentions_in(conversation, user, &pending)?,
                    None => BTreeSet::new(),
                };
                let mut view = self.with_thread(&object, user, &pending, &about)?;
                apply_pending(&mut view, &pending, user);
                Some(view)
            }
            _ => pending
                .iter()
                .find(|p| p.name == "message.post" && p.id("id") == Some(root))
                .and_then(|p| Some(posting(p, user, root, p.id("conversation")?))),
        };
        let mut replies = Vec::new();
        for reply in self.children(root)? {
            if reply.type_ref.name == builtin::chat_message() && reply.state == State::Live {
                replies.push(self.dressed(&reply, user, &pending)?);
            }
        }
        for p in &pending {
            if p.name == "message.post"
                && p.id("conversation") == Some(root)
                && let Some(id) = p.id("id")
                && self.object(id)?.is_none()
            {
                replies.push(posting(p, user, id, root));
            }
        }
        replies.retain(|m| !deleting(&pending, &m.id));
        replies.sort_by(|a, b| a.id.cmp(&b.id));
        let mut root_view = root_view.filter(|r| !deleting(&pending, &r.id));
        for m in replies.iter_mut().chain(root_view.as_mut()) {
            self.resolve_attachments(&mut m.attachments)?;
        }
        Ok(ThreadView {
            root: root_view,
            replies,
            draft: self.draft_on(root, user, &pending)?,
        })
    }

    /// What the user keeps for later across Chat, with their actions not yet final shown:
    /// the live messages they set a reminder on or saved, that the client holds.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn saved_messages(&self, user: PrincipalId) -> Result<SavedMessages> {
        let entries = self.outbox()?;
        let pending = pending(&entries);
        let mut marked = BTreeSet::new();
        for kind in [builtin::chat_saved(), builtin::chat_reminder()] {
            for a in self.annotations_of_kind(kind.as_str())? {
                if a.holder == Some(user) {
                    marked.insert(a.object);
                }
            }
        }
        for p in &pending {
            if !p.refused && matches!(p.name, "message.save" | "reminder.set") {
                marked.extend(p.id("message"));
            }
        }
        let mut reminders = Vec::new();
        let mut saved = Vec::new();
        for id in marked {
            let Some(kept) = self.kept(id, user, &pending)? else {
                continue;
            };
            if kept.message.reminder.is_some() {
                reminders.push(kept.clone());
            }
            if kept.message.saved {
                saved.push(kept);
            }
        }
        // Times in RFC 3339 and UTC, so their text sorts as they do.
        reminders.sort_by(|a, b| a.message.reminder.cmp(&b.message.reminder));
        saved.sort_by(|a, b| b.message.id.cmp(&a.message.id));
        Ok(SavedMessages { reminders, saved })
    }

    /// The live messages pinned in `conversation`, its replies among them, newest first, with
    /// the user's actions not yet final shown.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn pinned_messages(
        &self,
        conversation: ObjectId,
        user: PrincipalId,
    ) -> Result<Vec<KeptMessage>> {
        let entries = self.outbox()?;
        let pending = pending(&entries);
        // Only the pins in this conversation are read: the org may hold many.
        let mut marked: BTreeSet<ObjectId> = self
            .annotated_below(builtin::chat_pin().as_str(), conversation)?
            .into_iter()
            .collect();
        for p in &pending {
            if !p.refused && p.name == "message.pin" {
                marked.extend(p.id("message"));
            }
        }
        let mut pins = Vec::new();
        for id in marked {
            if let Some(kept) = self.kept(id, user, &pending)?
                && kept.message.pinned
                && kept.conversation == conversation.to_string()
            {
                pins.push(kept);
            }
        }
        pins.sort_by(|a, b| b.message.id.cmp(&a.message.id));
        Ok(pins)
    }

    /// A live message the client holds, dressed, with the conversation it is in.
    fn kept(
        &self,
        id: ObjectId,
        user: PrincipalId,
        pending: &[Pending<'_>],
    ) -> Result<Option<KeptMessage>> {
        let kind = builtin::chat_message();
        let Some(object) = self.object(id)? else {
            return Ok(None);
        };
        if object.type_ref.name != kind
            || object.state != State::Live
            || deleting(pending, &id.to_string())
        {
            return Ok(None);
        }
        let Some(parent) = object.parent else {
            return Ok(None);
        };
        let (conversation, thread) = match self.object(parent)? {
            Some(p) if p.type_ref.name == kind => match p.parent {
                Some(conversation) => (conversation, Some(parent.to_string())),
                None => return Ok(None),
            },
            Some(_) => (parent, None),
            None => return Ok(None),
        };
        let mut message = self.dressed(&object, user, pending)?;
        self.resolve_attachments(&mut message.attachments)?;
        Ok(Some(KeptMessage {
            message,
            conversation: conversation.to_string(),
            thread,
        }))
    }

    /// The user's draft on `on`: as the server sent it, with their changes not yet final.
    fn draft_on(
        &self,
        on: ObjectId,
        user: PrincipalId,
        pending: &[Pending<'_>],
    ) -> Result<Option<DraftView>> {
        let text = |v: &Value, field: &str| v.get(field).and_then(Value::as_str).map(str::to_owned);
        let mut draft = self
            .annotations(on)?
            .into_iter()
            .find(|a| a.kind == builtin::chat_draft() && a.holder == Some(user))
            .map(|a| DraftView {
                body: a.value.get("body").cloned().unwrap_or(Value::Null),
                attachments: unresolved(&a.value),
                send_at: text(&a.value, "send_at"),
                send_id: text(&a.value, "send_id"),
                pending: false,
            });
        for p in pending {
            if p.refused || p.id("on") != Some(on) {
                continue;
            }
            match p.name {
                "draft.save" => {
                    draft = Some(DraftView {
                        body: p.input.get("body").cloned().unwrap_or(Value::Null),
                        attachments: unresolved(p.input),
                        send_at: text(p.input, "send_at"),
                        send_id: text(p.input, "send_id"),
                        pending: true,
                    });
                }
                "draft.clear" => draft = None,
                _ => {}
            }
        }
        if let Some(draft) = &mut draft {
            self.resolve_attachments(&mut draft.attachments)?;
        }
        Ok(draft)
    }

    fn parent_of(&self, id: ObjectId) -> Result<Option<ObjectId>> {
        Ok(self.object(id)?.and_then(|o| o.parent))
    }

    /// A message with its reactions and pin, and the user's actions on it shown.
    fn dressed(
        &self,
        object: &Object,
        user: PrincipalId,
        pending: &[Pending<'_>],
    ) -> Result<MessageView> {
        let mut view = message(object);
        annotate(&mut view, &self.annotations(object.id)?, user);
        apply_pending(&mut view, pending, user);
        Ok(view)
    }

    /// The messages and replies in `conversation` that are about `user` and unread: their
    /// unread notifications after its read mark, as its mentions are counted.
    fn mentions_in(
        &self,
        conversation: ObjectId,
        user: PrincipalId,
        pending: &[Pending<'_>],
    ) -> Result<BTreeSet<ObjectId>> {
        let Some(object) = self.object(conversation)? else {
            return Ok(BTreeSet::new());
        };
        let floor = self.read_floor(&object, user, pending)?;
        Ok(self
            .unread_notifications(user)?
            .into_iter()
            .filter(|(id, path)| path.contains(&conversation) && floor.below(*id))
            .map(|(id, _)| id)
            .collect())
    }

    /// A message dressed, with what its thread holds: how many replies, the last one's time
    /// and who replied, the user's posts not yet final among them, and how many are about the
    /// user and unread, from `about`.
    fn with_thread(
        &self,
        object: &Object,
        user: PrincipalId,
        pending: &[Pending<'_>],
        about: &BTreeSet<ObjectId>,
    ) -> Result<MessageView> {
        let mut view = message(object);
        annotate(&mut view, &self.annotations(object.id)?, user);
        let mut replies: Vec<(ObjectId, String, String)> = Vec::new();
        for (id, by, at) in self.children_made(object.id)? {
            if !deleting(pending, &id.to_string()) {
                replies.push((id, by, rfc3339(at)));
            }
        }
        for p in pending {
            if p.name == "message.post"
                && !p.refused
                && p.id("conversation") == Some(object.id)
                && let Some(id) = p.id("id")
                && !replies.iter().any(|r| r.0 == id)
            {
                replies.push((id, user.to_string(), rfc3339(p.change.created_at)));
            }
        }
        replies.sort();
        view.replies = u32::try_from(replies.len()).unwrap_or(u32::MAX);
        view.thread_mentions =
            u32::try_from(replies.iter().filter(|r| about.contains(&r.0)).count())
                .unwrap_or(u32::MAX);
        view.last_reply_at = replies.last().map(|r| r.2.clone());
        let mut seen = BTreeSet::new();
        view.repliers = replies
            .into_iter()
            .filter_map(|(_, who, _)| seen.insert(who.clone()).then_some(who))
            .collect();
        Ok(view)
    }
}

/// Whether one of the user's actions not yet final deletes message `id`.
fn deleting(pending: &[Pending<'_>], id: &str) -> bool {
    pending.iter().any(|p| {
        p.name == "message.delete" && p.input.get("message").and_then(Value::as_str) == Some(id)
    })
}

/// Adds a message's reactions and pin, as the server sent them.
fn annotate(view: &mut MessageView, held: &[Annotation], user: PrincipalId) {
    let reaction = builtin::chat_reaction();
    let pin = builtin::chat_pin();
    let mut reactions: Vec<&Annotation> = held.iter().filter(|a| a.kind == reaction).collect();
    reactions.sort_by_key(|a| (a.set_at, a.id));
    for a in reactions {
        let Some(holder) = a.holder else { continue };
        react(view, &a.key, holder, user, true);
    }
    view.pinned = held.iter().any(|a| a.kind == pin);
    view.reminder = held
        .iter()
        .find(|a| a.kind == builtin::chat_reminder() && a.holder == Some(user))
        .and_then(|a| a.value.get("at")?.as_str().map(str::to_owned));
    view.saved = held
        .iter()
        .any(|a| a.kind == builtin::chat_saved() && a.holder == Some(user));
}

/// Adds or takes away `who`'s reaction with `emoji`.
fn react(view: &mut MessageView, emoji: &str, who: PrincipalId, user: PrincipalId, on: bool) {
    let who = who.to_string();
    let at = view.reactions.iter().position(|r| r.emoji == emoji);
    match (at, on) {
        (Some(i), true) => {
            if !view.reactions[i].people.contains(&who) {
                view.reactions[i].people.push(who);
            }
        }
        (None, true) => view.reactions.push(ReactionView {
            emoji: emoji.to_owned(),
            people: vec![who],
            mine: false,
        }),
        (Some(i), false) => {
            view.reactions[i].people.retain(|p| *p != who);
            if view.reactions[i].people.is_empty() {
                view.reactions.remove(i);
            }
        }
        (None, false) => {}
    }
    let user = user.to_string();
    for r in &mut view.reactions {
        r.mine = r.people.contains(&user);
    }
}

/// Shows the user's actions on a message that are not final: an edit's body, a reaction, a
/// pin. Each is shown as Chat will apply it, in the order made.
fn apply_pending(view: &mut MessageView, pending: &[Pending<'_>], user: PrincipalId) {
    let mine: Vec<&Pending<'_>> = pending
        .iter()
        .filter(|p| {
            !p.refused && p.input.get("message").and_then(Value::as_str) == Some(view.id.as_str())
        })
        .collect();
    for p in mine {
        let emoji = p.input.get("emoji").and_then(Value::as_str);
        match (p.name, emoji) {
            ("message.edit", _) => {
                view.body = p.input.get("body").cloned();
                if p.input.get("attachments").is_some() {
                    view.attachments = unresolved(p.input);
                }
                view.edited = true;
            }
            ("message.react", Some(emoji)) => react(view, emoji, user, user, true),
            ("message.unreact", Some(emoji)) => react(view, emoji, user, user, false),
            ("message.pin", _) => view.pinned = true,
            ("message.unpin", _) => view.pinned = false,
            ("reminder.set", _) => {
                view.reminder = p.input.get("at").and_then(Value::as_str).map(str::to_owned);
            }
            ("reminder.clear", _) => view.reminder = None,
            ("message.save", _) => view.saved = true,
            ("message.unsave", _) => view.saved = false,
            _ => continue,
        }
        view.pending = true;
    }
}

/// The files to attach, as ids, at most as many as a message holds.
fn ids(files: &[String]) -> Result<Vec<ObjectId>> {
    if files.len() > MAX_ATTACHMENTS {
        return Err(ClientError::NotAllowed(format!(
            "a message attaches at most {MAX_ATTACHMENTS} files"
        )));
    }
    files.iter().map(|f| parse_id(f)).collect()
}

/// The most files one message or mail item attaches (decision 0076).
pub const MAX_ATTACHMENTS: usize = 20;

/// An RFC 3339 time, in UTC.
pub(crate) fn time_of(text: &str) -> Result<String> {
    use time::format_description::well_known::Rfc3339;
    time::OffsetDateTime::parse(text, &Rfc3339)
        .ok()
        .and_then(|t| t.to_offset(time::UtcOffset::UTC).format(&Rfc3339).ok())
        .ok_or_else(|| ClientError::NotAllowed(format!("{text:?} is not a date and time")))
}

/// What the user asks Chat to do to messages, as outbox actions (decision 0054). Each returns
/// the action and the object that orders it with the user's other changes.
pub(crate) mod actions {
    use scribant_model::ObjectId;
    use serde_json::{Value, json};

    use crate::mutation::Op;

    pub(crate) fn act(object: ObjectId, name: &str, input: Value) -> Op {
        Op::Act {
            object,
            app: super::APP.to_owned(),
            name: name.to_owned(),
            target: None,
            input,
        }
    }

    /// Posts `body` as message `id` in `conversation`, or as a reply when it is a message.
    pub(crate) fn post(
        id: ObjectId,
        conversation: ObjectId,
        body: &Value,
        attachments: &[ObjectId],
        also_in_channel: bool,
    ) -> Op {
        let mut input = json!({
            "id": id.to_string(),
            "conversation": conversation.to_string(),
            "body": body,
            "also_in_channel": also_in_channel,
        });
        if !attachments.is_empty() {
            input["attachments"] = listed(attachments);
        }
        act(id, "message.post", input)
    }

    /// Changes the body of the user's message, based on `base`, and the files it attaches if
    /// `attachments` says.
    pub(crate) fn edit(
        message: ObjectId,
        base: u64,
        body: &Value,
        attachments: Option<&[ObjectId]>,
    ) -> Op {
        let mut input = json!({ "message": message.to_string(), "base": base, "body": body });
        if let Some(files) = attachments {
            input["attachments"] = listed(files);
        }
        act(message, "message.edit", input)
    }

    /// Ids, as an input lists them.
    fn listed(ids: &[ObjectId]) -> Value {
        Value::Array(ids.iter().map(|id| Value::String(id.to_string())).collect())
    }

    /// Moves a message to the trash, based on `base`.
    pub(crate) fn delete(message: ObjectId, base: u64) -> Op {
        act(
            message,
            "message.delete",
            json!({ "message": message.to_string(), "base": base }),
        )
    }

    /// Sets or clears the user's reaction.
    pub(crate) fn react(message: ObjectId, emoji: &str, on: bool) -> Op {
        let name = if on {
            "message.react"
        } else {
            "message.unreact"
        };
        act(
            message,
            name,
            json!({ "message": message.to_string(), "emoji": emoji }),
        )
    }

    /// Pins or unpins a message.
    pub(crate) fn pin(message: ObjectId, on: bool) -> Op {
        let name = if on { "message.pin" } else { "message.unpin" };
        act(message, name, json!({ "message": message.to_string() }))
    }

    /// Keeps the user's draft on a conversation or thread, scheduled to send at a time as a
    /// message with an id if `schedule` says so.
    pub(crate) fn save_draft(
        on: ObjectId,
        body: &Value,
        attachments: &[ObjectId],
        schedule: Option<(&str, ObjectId)>,
    ) -> Op {
        let mut input = json!({ "on": on.to_string(), "body": body });
        if !attachments.is_empty() {
            input["attachments"] = listed(attachments);
        }
        if let Some((send_at, send_id)) = schedule {
            input["send_at"] = json!(send_at);
            input["send_id"] = json!(send_id.to_string());
        }
        act(on, "draft.save", input)
    }

    /// Drops the user's draft on a conversation or thread.
    pub(crate) fn clear_draft(on: ObjectId) -> Op {
        act(on, "draft.clear", json!({ "on": on.to_string() }))
    }

    /// Whether `op` changes the user's draft on `on`, so a later change replaces it.
    pub(crate) fn changes_draft(op: &Op, on: ObjectId) -> bool {
        matches!(op, Op::Act { app, name, input, .. }
            if app == super::APP
                && (name == "draft.save" || name == "draft.clear")
                && input.get("on").and_then(Value::as_str) == Some(on.to_string().as_str()))
    }

    /// Stars a conversation for the user, or unstars it.
    pub(crate) fn star(conversation: ObjectId, on: bool) -> Op {
        let name = if on {
            "conversation.star"
        } else {
            "conversation.unstar"
        };
        act(
            conversation,
            name,
            json!({ "conversation": conversation.to_string() }),
        )
    }

    /// Marks a conversation read through one of its messages.
    pub(crate) fn read(conversation: ObjectId, through: ObjectId) -> Op {
        act(
            conversation,
            "conversation.read",
            json!({ "conversation": conversation.to_string(), "through": through.to_string() }),
        )
    }

    /// Whether `op` marks how far `conversation` is read, so a later mark replaces it.
    pub(crate) fn marks_read(op: &Op, conversation: ObjectId) -> bool {
        matches!(op, Op::Act { app, name, input, .. }
            if app == super::APP
                && name == "conversation.read"
                && input.get("conversation").and_then(Value::as_str)
                    == Some(conversation.to_string().as_str()))
    }

    /// Saves a message for the user, or unsaves it.
    pub(crate) fn save(message: ObjectId, on: bool) -> Op {
        let name = if on { "message.save" } else { "message.unsave" };
        act(message, name, json!({ "message": message.to_string() }))
    }

    /// Sets the user's reminder on a message for `at`, or clears it.
    pub(crate) fn reminder(message: ObjectId, at: Option<&str>) -> Op {
        match at {
            Some(at) => act(
                message,
                "reminder.set",
                json!({ "message": message.to_string(), "at": at }),
            ),
            None => act(
                message,
                "reminder.clear",
                json!({ "message": message.to_string() }),
            ),
        }
    }
}

impl crate::client::Account {
    /// Posts a message in a conversation, or a reply when `conversation` is a message, with
    /// the files it attaches: ids from [`Account::attach_file`], or files the user may share.
    /// With `also_in_channel`, a reply shows in the conversation too. Returns the new
    /// message's id, which it has at once: it shows as pending until Chat has posted it, and
    /// waits in the outbox until its files have uploaded (decision 0076).
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn post_message(
        &self,
        conversation: &str,
        body: Value,
        attachments: &[String],
        also_in_channel: bool,
    ) -> Result<String> {
        let conversation = parse_id(conversation)?;
        let attachments = ids(attachments)?;
        let id = ObjectId::generate();
        self.enqueue(actions::post(
            id,
            conversation,
            &body,
            &attachments,
            also_in_channel,
        ))
        .await?;
        Ok(id.to_string())
    }

    /// Changes the body of the user's own message, and with `attachments`, the files it
    /// attaches: those left out come off it. Without, they stay as they are.
    ///
    /// # Errors
    /// If `message` is not an id or the outbox cannot be written.
    pub async fn edit_message(
        &self,
        message: &str,
        body: Value,
        attachments: Option<&[String]>,
    ) -> Result<()> {
        let message = parse_id(message)?;
        let attachments = attachments.map(ids).transpose()?;
        let base = self.base(message).await?;
        self.enqueue(actions::edit(message, base, &body, attachments.as_deref()))
            .await
            .map(drop)
    }

    /// Moves a message to the trash: the user's own, or any if they may manage it.
    ///
    /// # Errors
    /// If `message` is not an id or the outbox cannot be written.
    pub async fn delete_message(&self, message: &str) -> Result<()> {
        let message = parse_id(message)?;
        let base = self.base(message).await?;
        self.enqueue(actions::delete(message, base)).await.map(drop)
    }

    /// Sets or clears the user's reaction with `emoji`.
    ///
    /// # Errors
    /// If `message` is not an id or the outbox cannot be written.
    pub async fn react(&self, message: &str, emoji: &str, on: bool) -> Result<()> {
        let message = parse_id(message)?;
        self.enqueue(actions::react(message, emoji, on))
            .await
            .map(drop)
    }

    /// Pins or unpins a message in its conversation.
    ///
    /// # Errors
    /// If `message` is not an id or the outbox cannot be written.
    pub async fn pin(&self, message: &str, on: bool) -> Result<()> {
        let message = parse_id(message)?;
        self.enqueue(actions::pin(message, on)).await.map(drop)
    }

    /// Keeps the user's draft in a conversation, or in a thread when `on` is a message, on
    /// every device they use (decision 0056). Saving again replaces a save not yet sent.
    ///
    /// # Errors
    /// If `on` is not an id or the outbox cannot be written.
    pub async fn save_draft(&self, on: &str, body: Value, attachments: &[String]) -> Result<()> {
        let on = parse_id(on)?;
        let attachments = ids(attachments)?;
        self.enqueue_replacing(
            actions::save_draft(on, &body, &attachments, None),
            move |op| actions::changes_draft(op, on),
        )
        .await
        .map(drop)
    }

    /// Schedules the user's draft in a conversation or thread to be sent at `send_at`, an RFC
    /// 3339 time, by the server, whether or not this device is on then. Returns the id the
    /// message will have.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if `send_at` is not a time; otherwise as
    /// [`Account::save_draft`]. Chat refuses a time over a year away, or a place the user may
    /// not post, which the outbox then shows.
    pub async fn schedule_message(
        &self,
        on: &str,
        body: Value,
        attachments: &[String],
        send_at: &str,
    ) -> Result<String> {
        let on = parse_id(on)?;
        let attachments = ids(attachments)?;
        let send_at = time_of(send_at)?;
        let id = ObjectId::generate();
        self.enqueue_replacing(
            actions::save_draft(on, &body, &attachments, Some((&send_at, id))),
            move |op| actions::changes_draft(op, on),
        )
        .await?;
        Ok(id.to_string())
    }

    /// Drops the user's draft in a conversation or thread, and any message it was scheduled to
    /// send.
    ///
    /// # Errors
    /// As [`Account::save_draft`].
    pub async fn clear_draft(&self, on: &str) -> Result<()> {
        let on = parse_id(on)?;
        self.enqueue_replacing(actions::clear_draft(on), move |op| {
            actions::changes_draft(op, on)
        })
        .await
        .map(drop)
    }

    /// Reminds the user of a message at `at`, an RFC 3339 time, or with none, no longer.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if `message` is not an id or `at` not a time; or if the
    /// outbox cannot be written.
    pub async fn remind(&self, message: &str, at: Option<&str>) -> Result<()> {
        let message = parse_id(message)?;
        let at = at.map(time_of).transpose()?;
        self.enqueue(actions::reminder(message, at.as_deref()))
            .await
            .map(drop)
    }

    /// Stars a conversation, keeping it at the top of the user's list, or unstars it.
    ///
    /// # Errors
    /// If `conversation` is not an id or the outbox cannot be written.
    pub async fn star(&self, conversation: &str, on: bool) -> Result<()> {
        let conversation = parse_id(conversation)?;
        self.enqueue(actions::star(conversation, on))
            .await
            .map(drop)
    }

    /// Marks a conversation read through `through`, one of its messages; an earlier one marks
    /// the rest unread. A mark not yet sent is replaced. The user's notifications on its
    /// messages through the mark are marked read with it, as they have now read them (decision
    /// 0145); a mark moved back leaves them read. A reply's are read in its thread (0088).
    ///
    /// # Errors
    /// If an id is not valid, the store cannot be read, or the outbox cannot be written.
    pub async fn mark_read(&self, conversation: &str, through: &str) -> Result<()> {
        let conversation = parse_id(conversation)?;
        let through = parse_id(through)?;
        self.enqueue_replacing(actions::read(conversation, through), move |op| {
            actions::marks_read(op, conversation)
        })
        .await?;
        let mark = id_bytes(through);
        self.read_notifications_where(move |on| {
            on.parent == Some(conversation) && id_bytes(on.id) <= mark
        })
        .await
        .map(drop)
    }

    /// Saves a message for the user, or unsaves it.
    ///
    /// # Errors
    /// If `message` is not an id or the outbox cannot be written.
    pub async fn save_message(&self, message: &str, on: bool) -> Result<()> {
        let message = parse_id(message)?;
        self.enqueue(actions::save(message, on)).await.map(drop)
    }

    /// Asks an app to do something, through the outbox (decision 0054): sent when the
    /// client is connected, at most once. `about` is the object it concerns, which orders it
    /// after the user's earlier changes to that object; none for an action that makes
    /// something new. Returns the change's id, whose outcome the outbox shows.
    ///
    /// # Errors
    /// If `app` or `about` is not valid, or the outbox cannot be written.
    pub async fn act(
        &self,
        app: &str,
        name: &str,
        about: Option<&str>,
        input: Value,
    ) -> Result<String> {
        app.parse::<scribant_model::Namespace>()
            .map_err(|_| ClientError::NotAllowed(format!("{app:?} is not an app id")))?;
        let object = about
            .map(parse_id)
            .transpose()?
            .unwrap_or_else(ObjectId::generate);
        self.enqueue(Op::Act {
            object,
            app: app.to_owned(),
            name: name.to_owned(),
            target: None,
            input,
        })
        .await
        .map(|id| id.to_string())
    }

    /// Reads back the page of a conversation's messages just older than the oldest it holds,
    /// each with its replies and annotations (spec 5.6, decision 0054). Returns whether the
    /// client now holds it back to its first message. Needs the device to be online.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user cannot view
    /// the conversation.
    pub async fn load_older(&self, conversation: &str) -> Result<bool> {
        let conversation = parse_id(conversation)?;
        self.handle
            .call_async(move |shared| async move {
                let org = shared.record()?.org;
                let (resyncs, oldest) = shared.with_store(|s| {
                    let oldest = s.children(conversation)?.into_iter().map(|o| o.id).min();
                    Ok((s.resyncs()?, oldest))
                })?;
                let objects = shared.online()?;
                let mut request = objects.list_request();
                {
                    let mut p = request.get();
                    p.set_parent(conversation.as_uuid().as_bytes());
                    p.set_older(true);
                    if let Some(oldest) = oldest {
                        p.set_before(oldest.as_uuid().as_bytes());
                    }
                    p.set_deep(true);
                    p.set_with_annotations(true);
                }
                let response = request.send().promise.await?;
                let r = response.get()?;
                let mut page = HistoryPage {
                    start: !r.get_more(),
                    ..HistoryPage::default()
                };
                for o in r.get_objects()? {
                    page.objects
                        .push(convert::read_object(org, o).map_err(protocol)?);
                }
                for a in r.get_annotations()? {
                    page.annotations
                        .push(convert::read_annotation(a).map_err(protocol)?);
                }
                let applied =
                    shared.with_store(|s| s.apply_history(conversation, resyncs, &page))?;
                if !applied {
                    // A snapshot replaced what the client held meanwhile; the next read
                    // starts again from what it holds now.
                    return Ok(false);
                }
                shared.changed(Change::Objects {
                    account: shared.id().to_owned(),
                });
                Ok(page.start)
            })
            .await
    }

    /// Makes sure the device holds `object`, which the user can view, to open it where it is
    /// (decision 0078). One older than its conversation's window, or Mail's, is read back to,
    /// with everything newer than it, so what the device holds has no gap and reads back on
    /// from there. A reply is read back with its thread. Returns whether the device holds it.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline and the device does not hold it;
    /// [`ClientError::Refused`] if the user cannot view it.
    pub async fn reveal(&self, object: &str) -> Result<bool> {
        let id = parse_id(object)?;
        let held = |id: ObjectId| {
            self.handle
                .call(move |shared| shared.with_store(|s| s.object(id)).map(|o| o.is_some()))
        };
        if held(id).await? {
            return Ok(true);
        }
        let fetched = self.fetch(id).await?;
        let Some(parent) = fetched.parent else {
            return Ok(false);
        };
        // A reply is read back with the message it answers, which is in the conversation.
        let parent_object = match self
            .handle
            .call(move |shared| shared.with_store(|s| s.object(parent)))
            .await?
        {
            Some(held) => held,
            None => self.fetch(parent).await?,
        };
        let (target, container) = if parent_object.type_ref.name == builtin::chat_message() {
            match parent_object.parent {
                Some(conversation) => (parent, conversation),
                None => return Ok(false),
            }
        } else {
            (id, parent)
        };
        let container = container.to_string();
        loop {
            if held(target).await? {
                return held(id).await;
            }
            if self.load_older(&container).await? && !held(target).await? {
                return Ok(false);
            }
        }
    }

    /// `id` as the server has it now, without keeping it.
    async fn fetch(&self, id: ObjectId) -> Result<Object> {
        self.handle
            .call_async(move |shared| async move {
                let org = shared.record()?.org;
                let objects = shared.online()?;
                let mut request = objects.get_request();
                request.get().set_id(id.as_uuid().as_bytes());
                let response = request.send().promise.await?;
                convert::read_object(org, response.get()?.get_object()?).map_err(protocol)
            })
            .await
    }
}

fn protocol(error: impl std::fmt::Display) -> ClientError {
    ClientError::Protocol(error.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::too_many_lines,
        reason = "tests"
    )]

    use scribant_model::{AnnotationId, DeviceId, OrgId, TypeName, names::TypeRef};
    use serde_json::json;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;
    use crate::mutation::Outcome;
    use crate::secrets::Secret;
    use crate::store::{AccountRecord, AnnotationUpdate, Scope};

    struct Fixture {
        store: LocalStore,
        user: PrincipalId,
        other: PrincipalId,
        org: OrgId,
        root: ObjectId,
        channel: ObjectId,
    }

    fn fixture() -> Fixture {
        let folder = std::env::temp_dir().join(format!("scribant-chat-test-{}", Uuid::now_v7()));
        let store = LocalStore::open(&folder, &Secret::random().unwrap()).unwrap();
        let user = PrincipalId::from_uuid(Uuid::now_v7());
        let org = OrgId::from_uuid(Uuid::now_v7());
        store
            .set_account(&AccountRecord {
                org,
                org_name: "Acme".into(),
                host: "acme.example".into(),
                port: 443,
                connect_to: None,
                extra_roots: Vec::new(),
                org_key: Vec::new(),
                device: DeviceId::from_uuid(Uuid::now_v7()),
                user,
                user_name: String::new(),
                pending: false,
            })
            .unwrap();
        let root = ObjectId::generate();
        let channel = ObjectId::generate();
        let mut f = Fixture {
            store,
            user,
            other: PrincipalId::from_uuid(Uuid::now_v7()),
            org,
            root,
            channel,
        };
        let root_object = f.object(root, None, "coldline.root", json!({}), user);
        let channel_object = f.object(
            channel,
            Some(root),
            "coldline.chat.channel",
            json!({ "name": "general", "kind": "open" }),
            user,
        );
        f.store
            .begin_resync(Scope::Container(root), &[root_object, channel_object], &[])
            .unwrap();
        f
    }

    impl Fixture {
        fn object(
            &self,
            id: ObjectId,
            parent: Option<ObjectId>,
            type_name: &str,
            body: Value,
            by: PrincipalId,
        ) -> Object {
            // Below its parent, as the store holds it; the root has no path.
            let path = parent.map_or_else(Vec::new, |p| {
                let mut path = self
                    .store
                    .object(p)
                    .unwrap()
                    .map(|o| o.path)
                    .unwrap_or_default();
                path.push(p);
                path
            });
            let now = OffsetDateTime::now_utc();
            Object {
                id,
                org: self.org,
                type_ref: TypeRef {
                    name: type_name.parse().unwrap(),
                    version: 1,
                },
                parent,
                path,
                version: 1,
                created_at: now,
                created_by: by,
                modified_at: now,
                modified_by: by,
                owner: by,
                inherits: true,
                inherits_capped: false,
                retention_class: None,
                classification: None,
                state: State::Live,
                trash: None,
                lifecycle_state: None,
                legal_hold: false,
                body,
            }
        }

        fn message(&self, id: ObjectId, parent: ObjectId, text: &str, by: PrincipalId) -> Object {
            self.object(
                id,
                Some(parent),
                "coldline.chat.message",
                json!({ "body": body(text) }),
                by,
            )
        }

        /// The server's answer to the next action in the outbox.
        fn answer(&mut self, outcome: &Outcome) -> Uuid {
            let next = self.store.next_batch().unwrap();
            let action = next.iter().find(|m| m.op.is_action()).unwrap().id;
            self.store.record_outcome(action, outcome).unwrap();
            action
        }

        fn conversation(&self) -> ConversationView {
            self.store
                .conversation_view(self.channel, self.user)
                .unwrap()
        }
    }

    fn reaction(message: ObjectId, emoji: &str, by: PrincipalId) -> Annotation {
        Annotation {
            id: AnnotationId::from_uuid(Uuid::now_v7()),
            object: message,
            kind: builtin::chat_reaction(),
            holder: Some(by),
            key: emoji.into(),
            shared: true,
            value: json!({}),
            version: 1,
            set_at: OffsetDateTime::now_utc(),
            set_by: by,
        }
    }

    fn body(text: &str) -> Value {
        json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] })
    }

    const fn acted(seq: u64) -> Outcome {
        Outcome::Acted { seq, data: None }
    }

    fn own(object: ObjectId, kind: TypeName, value: Value, by: PrincipalId) -> Annotation {
        Annotation {
            id: AnnotationId::from_uuid(Uuid::now_v7()),
            object,
            kind,
            holder: Some(by),
            key: String::new(),
            shared: false,
            value,
            version: 1,
            set_at: OffsetDateTime::now_utc(),
            set_by: by,
        }
    }

    fn pause() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    #[test]
    fn replies_about_the_user_are_read_by_their_thread_not_the_conversation() {
        let mut f = fixture();
        let membership = own(f.channel, builtin::chat_membership(), json!({}), f.user);
        let root = ObjectId::generate();
        let root_message = f.message(root, f.channel, "New pass at job details", f.user);
        f.store
            .apply_events(&[root_message], &[AnnotationUpdate::Set(membership)], 2)
            .unwrap();
        // Read through the root, the conversation's newest message; then two replies to the
        // user in its thread, which notify them.
        let read = own(
            f.channel,
            builtin::chat_read(),
            json!({ "through": root.to_string(), "at": "2026-11-16T17:00:00Z" }),
            f.user,
        );
        pause();
        let replies = [ObjectId::generate(), ObjectId::generate()];
        let objects: Vec<Object> = replies
            .iter()
            .map(|id| f.message(*id, root, "Looks good", f.other))
            .collect();
        let notified = |reply: ObjectId, key: &str| Annotation {
            key: key.into(),
            value: json!({ "trigger": "reply", "read": false }),
            ..own(reply, builtin::notification(), json!({}), f.user)
        };
        let first = notified(replies[0], "n1");
        f.store
            .apply_events(
                &objects,
                &[
                    AnnotationUpdate::Set(read),
                    AnnotationUpdate::Set(first),
                    AnnotationUpdate::Set(notified(replies[1], "n2")),
                ],
                3,
            )
            .unwrap();

        let counts = |f: &Fixture| {
            let list = f.store.conversation_list(f.user).unwrap();
            let entry = list
                .spaces
                .iter()
                .flat_map(|s| s.channels.iter())
                .find(|c| c.id == f.channel.to_string())
                .cloned()
                .unwrap();
            let shown = f.conversation();
            let thread = shown
                .messages
                .iter()
                .find(|m| m.id == root.to_string())
                .unwrap();
            (entry.unread, entry.mentions, thread.thread_mentions)
        };
        // The conversation is read, yet the replies after its mark are about the user: its
        // mentions, shown on the thread they are in.
        assert_eq!(counts(&f), (0, 2, 2));
        let thread = f.store.thread_view(root, f.user).unwrap();
        assert_eq!(thread.root.unwrap().thread_mentions, 2);

        // Opening the thread marks them read; the counts fall at once, before the server answers.
        f.store
            .enqueue(Op::Annotate {
                object: replies[0],
                kind: builtin::notification().as_str().into(),
                key: "n1".into(),
                value: json!({ "trigger": "reply", "read": true }),
            })
            .unwrap();
        assert_eq!(counts(&f), (0, 1, 1));
    }

    /// Spec 10.1: a channel of an archived space is archived with it, whether joined or only
    /// there to join, and is as it was once the space is brought back.
    #[test]
    fn an_archived_space_takes_its_channels_with_it() {
        let mut f = fixture();
        let (space, joined, other) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        let mut platform = f.object(
            space,
            Some(f.root),
            "coldline.space",
            json!({ "name": "Platform" }),
            f.user,
        );
        let channel = |id, name: &str| {
            f.object(
                id,
                Some(space),
                "coldline.chat.channel",
                json!({ "name": name, "kind": "open" }),
                f.other,
            )
        };
        let names = |entries: &[crate::conversations::ConversationEntry]| -> Vec<String> {
            entries.iter().filter_map(|e| e.name.clone()).collect()
        };
        let membership = own(joined, builtin::chat_membership(), json!({}), f.user);
        let first = [
            platform.clone(),
            channel(joined, "sync"),
            channel(other, "infra"),
        ];
        f.store
            .apply_events(&first, &[AnnotationUpdate::Set(membership)], 3)
            .unwrap();
        let list = f.store.conversation_list(f.user).unwrap();
        assert!(!list.spaces[0].channels[0].archived);
        // The fixture's own channel, outside the space, and the space's other one.
        assert_eq!(names(&list.others), ["general", "infra"]);

        platform.lifecycle_state = Some("archived".into());
        platform.version += 1;
        f.store.apply_events(&[platform.clone()], &[], 4).unwrap();
        let list = f.store.conversation_list(f.user).unwrap();
        // Still found, to be read; the one never joined is no longer offered.
        assert!(list.spaces[0].channels[0].archived);
        assert_eq!(names(&list.others), ["general"]);
        assert_eq!(f.store.archived_spaces().unwrap(), [space].into());

        platform.lifecycle_state = Some("active".into());
        platform.version += 1;
        f.store.apply_events(&[platform], &[], 5).unwrap();
        let list = f.store.conversation_list(f.user).unwrap();
        assert!(!list.spaces[0].channels[0].archived);
        // The fixture's own channel, outside the space, and the space's other one.
        assert_eq!(names(&list.others), ["general", "infra"]);
        assert!(f.store.archived_spaces().unwrap().is_empty());
    }

    #[test]
    fn the_list_counts_what_is_unread_and_about_the_user() {
        let mut f = fixture();
        let space = ObjectId::generate();
        let joined = ObjectId::generate();
        let other = ObjectId::generate();
        let archived = ObjectId::generate();
        let direct = ObjectId::generate();
        let mut objects = vec![
            f.object(
                space,
                Some(f.root),
                "coldline.space",
                json!({ "name": "Platform" }),
                f.user,
            ),
            f.object(
                joined,
                Some(space),
                "coldline.chat.channel",
                json!({ "name": "sync", "kind": "open", "topic": "Sync" }),
                f.other,
            ),
            f.object(
                other,
                Some(space),
                "coldline.chat.channel",
                json!({ "name": "infra", "kind": "open" }),
                f.other,
            ),
            f.object(
                direct,
                None,
                "coldline.chat.direct",
                json!({ "participants": [f.user.to_string(), f.other.to_string()] }),
                f.other,
            ),
        ];
        let mut gone = f.object(
            archived,
            Some(space),
            "coldline.chat.channel",
            json!({ "name": "old", "kind": "open" }),
            f.other,
        );
        gone.lifecycle_state = Some("archived".into());
        objects.push(gone);
        // Before Ben joined: not unread.
        let before = ObjectId::generate();
        objects.push(f.message(before, joined, "before", f.other));
        pause();
        let membership = own(joined, builtin::chat_membership(), json!({}), f.user);
        pause();
        let mut after = Vec::new();
        for words in ["one", "two", "three"] {
            let id = ObjectId::generate();
            objects.push(f.message(id, joined, words, f.other));
            after.push(id);
            pause();
        }
        let mine = ObjectId::generate();
        objects.push(f.message(mine, joined, "mine", f.user));
        let notice = ObjectId::generate();
        objects.push(f.object(
            notice,
            Some(joined),
            "coldline.chat.message",
            json!({ "notice": "joined" }),
            f.other,
        ));
        let dm = ObjectId::generate();
        objects.push(f.message(dm, direct, "hi", f.other));
        let mention = Annotation {
            key: "n1".into(),
            value: json!({ "trigger": "mention", "read": false }),
            ..own(after[2], builtin::notification(), json!({}), f.user)
        };
        let seen = Annotation {
            key: "n2".into(),
            value: json!({ "trigger": "mention", "read": true }),
            ..own(after[1], builtin::notification(), json!({}), f.user)
        };
        f.store
            .apply_events(
                &objects,
                &[
                    AnnotationUpdate::Set(membership),
                    AnnotationUpdate::Set(mention),
                    AnnotationUpdate::Set(seen),
                ],
                3,
            )
            .unwrap();

        let list = f.store.conversation_list(f.user).unwrap();
        assert!(list.starred.is_empty());
        assert_eq!(list.spaces.len(), 1);
        assert_eq!(list.spaces[0].name, "Platform");
        let sync = &list.spaces[0].channels[0];
        assert_eq!(
            (sync.name.as_deref(), sync.topic.as_deref()),
            (Some("sync"), Some("Sync"))
        );
        assert_eq!((sync.unread, sync.mentions), (3, 1));
        assert_eq!(list.direct.len(), 1);
        assert_eq!(list.direct[0].participants, vec![f.other.to_string()]);
        assert_eq!((list.direct[0].unread, list.direct[0].mentions), (1, 0));
        assert!(list.direct[0].last_message_at.is_some());
        // The newest message of each, in brief: the direct one's words, and sync's notice.
        let newest = list.direct[0].last.as_ref().unwrap();
        assert_eq!(
            (
                newest.id.as_str(),
                newest.author.as_str(),
                newest.words.as_str(),
                newest.files
            ),
            (
                dm.to_string().as_str(),
                f.other.to_string().as_str(),
                "hi",
                0
            )
        );
        let newest = sync.last.as_ref().unwrap();
        assert_eq!(
            (
                newest.id.clone(),
                newest.notice.as_deref(),
                newest.words.as_str()
            ),
            (notice.to_string(), Some("joined"), "")
        );
        // General and Infra may be joined; the archived channel is not offered.
        let others: Vec<_> = list
            .others
            .iter()
            .map(|e| e.name.clone().unwrap())
            .collect();
        assert_eq!(others, vec!["general", "infra"]);

        // Read through the second, as the server sent it: one left, and it is the mention.
        let read = own(
            joined,
            builtin::chat_read(),
            json!({ "through": after[1].to_string(), "at": "2026-11-16T09:00:00Z" }),
            f.user,
        );
        f.store
            .apply_events(&[], &[AnnotationUpdate::Set(read)], 4)
            .unwrap();
        let sync = f.store.conversation_list(f.user).unwrap().spaces[0].channels[0].clone();
        assert_eq!((sync.unread, sync.mentions), (1, 1));

        // Ben's changes show at once: read to the end, starred, and Infra joined.
        f.store.enqueue(actions::read(joined, after[2])).unwrap();
        f.store.enqueue(actions::star(joined, true)).unwrap();
        f.store
            .enqueue(actions::act(
                other,
                "channel.join",
                json!({ "channel": other.to_string() }),
            ))
            .unwrap();
        let list = f.store.conversation_list(f.user).unwrap();
        assert_eq!(list.starred.len(), 1);
        let starred = &list.starred[0];
        assert!(starred.pending && starred.starred);
        assert_eq!((starred.unread, starred.mentions), (0, 0));
        assert_eq!(list.spaces[0].channels[0].name.as_deref(), Some("infra"));
        assert_eq!(list.others.len(), 1);

        // Marked back to the first. The mark before is kept, since the star waits on it; the
        // newest shows.
        let replaces = |op: &Op| actions::marks_read(op, joined);
        f.store
            .enqueue_replacing(actions::read(joined, after[0]), replaces)
            .unwrap();
        let reads = f
            .store
            .outbox()
            .unwrap()
            .into_iter()
            .filter(|e| actions::marks_read(&e.mutation.op, joined))
            .count();
        assert_eq!(reads, 2);
        let starred = &f.store.conversation_list(f.user).unwrap().starred[0];
        assert_eq!(starred.unread, 2);

        // A mark that nothing waits on is replaced by the next.
        f.store
            .enqueue_replacing(actions::read(joined, after[1]), replaces)
            .unwrap();
        let reads = f
            .store
            .outbox()
            .unwrap()
            .into_iter()
            .filter(|e| actions::marks_read(&e.mutation.op, joined))
            .count();
        assert_eq!(reads, 2);
        let starred = &f.store.conversation_list(f.user).unwrap().starred[0];
        assert_eq!(starred.unread, 1);

        // A channel made, and a conversation opened, show before the server has them.
        let made = ObjectId::generate();
        f.store
            .enqueue(actions::act(space, "channel.create", json!({ "id": made.to_string(), "space": space.to_string(), "name": "new", "kind": "private" })))
            .unwrap();
        let opened = ObjectId::generate();
        let third = PrincipalId::from_uuid(Uuid::now_v7());
        f.store
            .enqueue(actions::act(f.root, "direct.open", json!({ "id": opened.to_string(), "participants": [f.user.to_string(), third.to_string()] })))
            .unwrap();
        let list = f.store.conversation_list(f.user).unwrap();
        let new = list.spaces[0]
            .channels
            .iter()
            .find(|c| c.id == made.to_string())
            .unwrap();
        assert!(new.pending && new.kind == "private");
        let new = list
            .direct
            .iter()
            .find(|c| c.id == opened.to_string())
            .unwrap();
        assert_eq!(new.participants, vec![third.to_string()]);
    }

    #[test]
    fn a_direct_conversation_the_people_had_takes_what_was_queued_for_the_one_chosen() {
        let mut f = fixture();
        let (chosen, theirs) = (ObjectId::generate(), ObjectId::generate());
        let open = f
            .store
            .enqueue(actions::act(
                f.root,
                "direct.open",
                json!({ "id": chosen.to_string(), "participants": [f.other.to_string()] }),
            ))
            .unwrap();
        f.store
            .enqueue(actions::post(
                ObjectId::generate(),
                chosen,
                &body("Hello"),
                &[],
                false,
            ))
            .unwrap();
        f.store.enqueue(actions::star(chosen, true)).unwrap();
        let named = |e: &Entry| serde_json::to_string(&e.mutation).unwrap();

        // Answered with the conversation chosen: nothing moves.
        let same = Outcome::Acted {
            seq: 9,
            data: Some(json!({ "conversation": { "id": chosen.to_string() } })),
        };
        let opened = f.store.outbox().unwrap().remove(0);
        assert_eq!(opened_elsewhere(&opened.mutation.op, &same), None);

        // Answered with theirs: what waited for the one chosen goes there.
        let answer = Outcome::Acted {
            seq: 9,
            data: Some(json!({ "conversation": { "id": theirs.to_string() } })),
        };
        assert_eq!(
            opened_elsewhere(&opened.mutation.op, &answer),
            Some((chosen, theirs))
        );
        f.store.record_outcome(open, &answer).unwrap();
        let outbox = f.store.outbox().unwrap();
        assert!(
            outbox
                .iter()
                .all(|e| !named(e).contains(&chosen.to_string()))
        );
        assert!(named(&outbox[1]).contains(&theirs.to_string()));
        assert_eq!(outbox[2].mutation.op.object(), theirs);
        assert_eq!(f.store.moved_to(chosen).unwrap(), theirs);
        assert_eq!(f.store.moved_to(theirs).unwrap(), theirs);

        // So does what is queued for it later; the list shows theirs, and says where it went.
        f.store
            .enqueue(actions::post(
                ObjectId::generate(),
                chosen,
                &body("Again"),
                &[],
                false,
            ))
            .unwrap();
        let later = f.store.outbox().unwrap().pop().unwrap();
        assert!(named(&later).contains(&theirs.to_string()));
        let list = f.store.conversation_list(f.user).unwrap();
        assert_eq!(
            list.moved.get(&chosen.to_string()),
            Some(&theirs.to_string())
        );
        let shown: Vec<&str> = list
            .starred
            .iter()
            .chain(&list.direct)
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(shown, [theirs.to_string()]);

        // A screen still watching the one chosen wakes for what arrives in theirs.
        let arriving = f.message(ObjectId::generate(), theirs, "Hi", f.other);
        let touched = crate::touched::Touched::by_events(&f.store, &[arriving], &[]).unwrap();
        assert!(touched.within(chosen, &[crate::touched::Area::Chat]));
    }

    #[test]
    fn what_a_change_touches_is_placed_in_its_conversation() {
        use crate::touched::{Area, Touched};
        let mut f = fixture();
        let (message, reply) = (ObjectId::generate(), ObjectId::generate());
        let posted = f.message(message, f.channel, "Hello", f.other);
        f.store.apply_events(&[posted], &[], 3).unwrap();
        let in_channel =
            |t: &Touched, area: Area| t.within(f.channel, &[area]) && !t.any(&[Area::Mail]);

        // A reply arriving, and a reaction on the message it answers.
        let answer = f.message(reply, message, "Hi", f.other);
        let reacted = reaction(message, "👍", f.other);
        let touched = Touched::by_events(
            &f.store,
            std::slice::from_ref(&answer),
            &[AnnotationUpdate::Set(reacted.clone())],
        )
        .unwrap();
        assert!(in_channel(&touched, Area::Chat));
        assert!(!touched.any(&[Area::Other, Area::Files]));
        f.store
            .apply_events(&[answer], &[AnnotationUpdate::Set(reacted.clone())], 4)
            .unwrap();
        // Cleared, it is known by what the store held.
        let cleared =
            Touched::by_events(&f.store, &[], &[AnnotationUpdate::Cleared(reacted.id)]).unwrap();
        assert!(in_channel(&cleared, Area::Chat));

        // The user's own: a reply posted in the thread, a draft kept, the channel starred.
        for op in [
            actions::post(ObjectId::generate(), message, &body("Me too"), &[], false),
            actions::save_draft(f.channel, &body("Later"), &[], None),
            actions::star(f.channel, true),
        ] {
            let id = f.store.enqueue(op).unwrap();
            let entry = f.store.entry(id).unwrap().unwrap();
            let touched = Touched::by_mutations(&f.store, [&entry.mutation]).unwrap();
            assert!(in_channel(&touched, Area::Chat), "{:?}", entry.mutation.op);
        }
        // A space is somewhere else again.
        let space = f.object(
            ObjectId::generate(),
            Some(f.root),
            "coldline.space",
            json!({ "name": "Platform" }),
            f.user,
        );
        let touched = Touched::by_events(&f.store, &[space], &[]).unwrap();
        assert!(touched.any(&[Area::Other]));
    }

    #[test]
    fn chat_s_list_kept_between_passes_follows_every_change() {
        let mut f = fixture();
        // The list as the cache makes it, and as it is made from nothing: they must agree.
        let agrees = |f: &Fixture| {
            let kept = f.store.conversation_list(f.user).unwrap();
            f.store.chat_list.clear();
            let fresh = f.store.conversation_list(f.user).unwrap();
            assert_eq!(kept, fresh);
            fresh
        };
        let joined = own(f.channel, builtin::chat_membership(), json!({}), f.user);
        f.store
            .apply_events(&[], &[AnnotationUpdate::Set(joined.clone())], 3)
            .unwrap();
        assert_eq!(agrees(&f).spaces[0].channels[0].unread, 0);

        // Messages arrive, and the user reads through the first.
        let (first, second) = (ObjectId::generate(), ObjectId::generate());
        let one = f.message(first, f.channel, "One", f.other);
        f.store.apply_events(&[one], &[], 4).unwrap();
        assert_eq!(agrees(&f).spaces[0].channels[0].unread, 1);
        let two = f.message(second, f.channel, "Two", f.other);
        f.store.apply_events(&[two], &[], 5).unwrap();
        assert_eq!(agrees(&f).spaces[0].channels[0].unread, 2);
        let read = own(
            f.channel,
            builtin::chat_read(),
            json!({ "through": first.to_string() }),
            f.user,
        );
        f.store
            .apply_events(&[], &[AnnotationUpdate::Set(read)], 6)
            .unwrap();
        assert_eq!(agrees(&f).spaces[0].channels[0].unread, 1);

        // The newest is forgotten; the channel is renamed; a direct conversation opens.
        f.store.forget(&[second]).unwrap();
        assert_eq!(agrees(&f).spaces[0].channels[0].unread, 0);
        let mut renamed = f.store.object(f.channel).unwrap().unwrap();
        renamed.body = json!({ "name": "random", "kind": "open" });
        renamed.version = 2;
        let direct = ObjectId::generate();
        let opened = f.object(
            direct,
            Some(f.root),
            "coldline.chat.direct",
            json!({ "participants": [f.user.to_string(), f.other.to_string()] }),
            f.other,
        );
        f.store.apply_events(&[renamed, opened], &[], 7).unwrap();
        let hi = f.message(ObjectId::generate(), direct, "Hi", f.other);
        f.store.apply_events(&[hi], &[], 8).unwrap();
        let list = agrees(&f);
        assert_eq!(list.spaces[0].channels[0].name.as_deref(), Some("random"));
        assert_eq!(list.direct[0].unread, 1);

        // The user leaves the channel, and the direct conversation is forgotten.
        f.store
            .apply_events(&[], &[AnnotationUpdate::Cleared(joined.id)], 9)
            .unwrap();
        f.store.forget(&[direct]).unwrap();
        let list = agrees(&f);
        assert!(list.spaces.is_empty() && list.direct.is_empty());
        assert_eq!(list.others.len(), 1);
    }

    #[test]
    fn a_saved_message_shows_saved() {
        let mut f = fixture();
        let message = ObjectId::generate();
        let posted = f.message(message, f.channel, "Hello", f.other);
        let saved = own(message, builtin::chat_saved(), json!({}), f.user);
        f.store
            .apply_events(&[posted], &[AnnotationUpdate::Set(saved)], 3)
            .unwrap();
        assert!(f.conversation().messages[0].saved);
        f.store.enqueue(actions::save(message, false)).unwrap();
        assert!(!f.conversation().messages[0].saved);
    }

    #[test]
    fn saved_lists_reminders_soonest_then_saved_newest_and_pins_list_their_conversations() {
        let mut f = fixture();
        let (old, new, reply, pinned) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        let objects = [
            f.message(old, f.channel, "Old", f.other),
            f.message(new, f.channel, "New", f.other),
            f.message(reply, old, "A reply", f.other),
            f.message(pinned, f.channel, "Pinned", f.other),
        ];
        let mut pin = own(pinned, builtin::chat_pin(), json!({}), f.other);
        (pin.holder, pin.shared) = (None, true);
        let marks = [
            own(old, builtin::chat_saved(), json!({}), f.user),
            own(new, builtin::chat_saved(), json!({}), f.user),
            own(
                reply,
                builtin::chat_reminder(),
                json!({ "at": "2099-01-02T09:00:00Z" }),
                f.user,
            ),
            own(
                new,
                builtin::chat_reminder(),
                json!({ "at": "2099-01-01T09:00:00Z" }),
                f.user,
            ),
            // Someone else's, which is not the user's to list.
            own(pinned, builtin::chat_saved(), json!({}), f.other),
            pin,
        ];
        f.store
            .apply_events(&objects, &marks.map(AnnotationUpdate::Set), 3)
            .unwrap();
        let ids = |kept: &[KeptMessage]| {
            kept.iter()
                .map(|k| k.message.id.clone())
                .collect::<Vec<_>>()
        };
        let listed = f.store.saved_messages(f.user).unwrap();
        assert_eq!(ids(&listed.reminders), [new.to_string(), reply.to_string()]);
        assert_eq!(ids(&listed.saved), [new.to_string(), old.to_string()]);
        let in_thread = &listed.reminders[1];
        assert_eq!(in_thread.conversation, f.channel.to_string());
        assert_eq!(in_thread.thread, Some(old.to_string()));

        // What the user does shows at once.
        f.store.enqueue(actions::save(old, false)).unwrap();
        f.store.enqueue(actions::save(pinned, true)).unwrap();
        f.store.enqueue(actions::reminder(reply, None)).unwrap();
        let listed = f.store.saved_messages(f.user).unwrap();
        assert_eq!(ids(&listed.reminders), [new.to_string()]);
        assert_eq!(ids(&listed.saved), [pinned.to_string(), new.to_string()]);

        let pins = f.store.pinned_messages(f.channel, f.user).unwrap();
        assert_eq!(ids(&pins), [pinned.to_string()]);
        f.store.enqueue(actions::pin(old, true)).unwrap();
        f.store.enqueue(actions::pin(pinned, false)).unwrap();
        let pins = f.store.pinned_messages(f.channel, f.user).unwrap();
        assert_eq!(ids(&pins), [old.to_string()]);
        assert!(f.store.pinned_messages(f.root, f.user).unwrap().is_empty());
    }

    #[test]
    fn a_draft_saved_again_replaces_the_save_not_yet_sent() {
        let mut f = fixture();
        let replaces = |op: &Op| actions::changes_draft(op, f.channel);
        f.store
            .enqueue_replacing(
                actions::save_draft(f.channel, &body("H"), &[], None),
                replaces,
            )
            .unwrap();
        // One on its way is replaced too; its answer is then dropped, and this one follows.
        let sending = f.store.next_batch().unwrap()[0].id;
        f.store
            .enqueue_replacing(
                actions::save_draft(f.channel, &body("He"), &[], None),
                replaces,
            )
            .unwrap();
        assert!(!f.store.record_outcome(sending, &acted(2)).unwrap());
        let id = ObjectId::generate();
        f.store
            .enqueue_replacing(
                actions::save_draft(
                    f.channel,
                    &body("Hello"),
                    &[],
                    Some(("2026-12-01T09:00:00Z", id)),
                ),
                replaces,
            )
            .unwrap();
        // A reaction elsewhere is not a draft, and stays.
        f.store
            .enqueue(actions::react(ObjectId::generate(), "👍", true))
            .unwrap();
        let queued = f.store.outbox().unwrap();
        assert_eq!(queued.len(), 2);
        let draft = f.conversation().draft.unwrap();
        assert_eq!(draft.body, body("Hello"));
        assert_eq!(draft.send_at.as_deref(), Some("2026-12-01T09:00:00Z"));
        assert_eq!(draft.send_id, Some(id.to_string()));
        assert!(draft.pending);

        // Cleared before it was sent: nothing shows, and only the clear is left to send.
        f.store
            .enqueue_replacing(actions::clear_draft(f.channel), replaces)
            .unwrap();
        assert_eq!(f.conversation().draft, None);
        assert_eq!(f.store.outbox().unwrap().len(), 2);
    }

    #[test]
    fn drafts_and_reminders_show_as_synced_with_the_users_changes() {
        let mut f = fixture();
        let message = ObjectId::generate();
        let posted = f.message(message, f.channel, "Hello", f.other);
        // Ben's draft and reminder came from another device; the other person's are not shown.
        let mine = own(
            f.channel,
            builtin::chat_draft(),
            json!({ "body": body("from my phone") }),
            f.user,
        );
        let reply = own(
            message,
            builtin::chat_draft(),
            json!({ "body": body("a reply"), "send_at": "2026-12-01T09:00:00Z", "send_id": ObjectId::generate().to_string() }),
            f.user,
        );
        let reminder = own(
            message,
            builtin::chat_reminder(),
            json!({ "at": "2026-12-02T08:00:00Z" }),
            f.user,
        );
        let theirs = own(
            message,
            builtin::chat_reminder(),
            json!({ "at": "2026-12-03T08:00:00Z" }),
            f.other,
        );
        f.store
            .apply_events(
                &[posted],
                &[
                    AnnotationUpdate::Set(mine),
                    AnnotationUpdate::Set(reply),
                    AnnotationUpdate::Set(reminder),
                    AnnotationUpdate::Set(theirs),
                ],
                3,
            )
            .unwrap();
        let view = f.conversation();
        let draft = view.draft.unwrap();
        assert_eq!((draft.body, draft.pending), (body("from my phone"), false));
        assert_eq!(
            view.messages[0].reminder.as_deref(),
            Some("2026-12-02T08:00:00Z")
        );
        let thread = f.store.thread_view(message, f.user).unwrap();
        let draft = thread.draft.unwrap();
        assert_eq!(draft.send_at.as_deref(), Some("2026-12-01T09:00:00Z"));

        // The user moves the reminder, then clears it: each shows at once.
        f.store
            .enqueue(actions::reminder(message, Some("2026-12-05T08:00:00Z")))
            .unwrap();
        let shown = &f.conversation().messages[0];
        assert_eq!(shown.reminder.as_deref(), Some("2026-12-05T08:00:00Z"));
        assert!(shown.pending);
        f.store.enqueue(actions::reminder(message, None)).unwrap();
        assert_eq!(f.conversation().messages[0].reminder, None);
        f.answer(&acted(4));
    }

    #[test]
    fn a_posted_message_shows_at_once_and_then_as_the_server_sent_it() {
        let mut f = fixture();
        let id = ObjectId::generate();
        f.store
            .enqueue(actions::post(id, f.channel, &body("Hello"), &[], false))
            .unwrap();
        let shown = f.conversation().messages;
        assert_eq!(shown.len(), 1);
        assert!(shown[0].pending && shown[0].version == 0);
        assert_eq!(shown[0].author, f.user.to_string());
        assert_eq!(shown[0].body, Some(body("Hello")));

        // Done, but the client has not caught up: still shown, still pending.
        f.answer(&acted(5));
        assert!(f.conversation().messages[0].pending);
        f.store.finalise().unwrap();
        assert_eq!(f.store.outbox().unwrap().len(), 1);

        // The message arrives at seq 5: the server's copy shows, and the change is final.
        let posted = f.message(id, f.channel, "Hello", f.user);
        f.store.apply_events(&[posted], &[], 5).unwrap();
        f.store.finalise().unwrap();
        assert!(f.store.outbox().unwrap().is_empty());
        let shown = f.conversation().messages;
        assert_eq!(shown.len(), 1);
        assert!(!shown[0].pending && shown[0].version == 1);
    }

    #[test]
    fn a_refused_post_stays_until_it_is_discarded() {
        let mut f = fixture();
        f.store
            .enqueue(actions::post(
                ObjectId::generate(),
                f.channel,
                &body("Hi"),
                &[],
                false,
            ))
            .unwrap();
        let change = f.answer(&Outcome::Refused {
            reason: "the channel is archived".into(),
        });
        let shown = f.conversation().messages;
        assert!(!shown[0].pending);
        let refused = shown[0].refused.clone().unwrap();
        assert_eq!(refused.change, change.to_string());
        assert_eq!(
            refused.refusal,
            Refusal::Refused {
                reason: "the channel is archived".into()
            }
        );
        f.store.discard(change).unwrap();
        assert!(f.conversation().messages.is_empty());
    }

    #[test]
    fn edits_reactions_pins_and_deletes_show_at_once() {
        let mut f = fixture();
        let (mine, theirs) = (ObjectId::generate(), ObjectId::generate());
        let objects = [
            f.message(mine, f.channel, "Mine", f.user),
            f.message(theirs, f.channel, "Theirs", f.other),
        ];
        let reacted = reaction(theirs, "👍", f.other);
        f.store
            .apply_events(&objects, &[AnnotationUpdate::Set(reacted)], 3)
            .unwrap();
        let shown = f.conversation().messages;
        assert_eq!(shown[1].reactions[0].people, vec![f.other.to_string()]);
        assert!(!shown[1].reactions[0].mine);

        f.store.enqueue(actions::react(theirs, "👍", true)).unwrap();
        f.store.enqueue(actions::react(theirs, "🎉", true)).unwrap();
        f.store.enqueue(actions::pin(theirs, true)).unwrap();
        f.store
            .enqueue(actions::edit(mine, 1, &body("Mine, edited"), None))
            .unwrap();
        let shown = f.conversation().messages;
        let (m, t) = (&shown[0], &shown[1]);
        assert!(m.pending && m.edited);
        assert_eq!(m.body, Some(body("Mine, edited")));
        assert!(t.pending && t.pinned);
        assert_eq!(t.reactions.len(), 2);
        assert_eq!(t.reactions[0].people.len(), 2);
        assert!(t.reactions[0].mine && t.reactions[1].mine);

        f.store
            .enqueue(actions::react(theirs, "🎉", false))
            .unwrap();
        f.store.enqueue(actions::delete(mine, 1)).unwrap();
        let shown = f.conversation().messages;
        assert_eq!(shown.len(), 1, "the deleted message is gone");
        assert_eq!(shown[0].reactions.len(), 1);

        // A refused reaction stops showing; the server's copy stands.
        let mut f = fixture();
        f.store
            .apply_events(&[f.message(theirs, f.channel, "Theirs", f.other)], &[], 1)
            .unwrap();
        f.store.enqueue(actions::react(theirs, "👍", true)).unwrap();
        f.answer(&Outcome::Denied {
            verb: "comment".into(),
        });
        let shown = f.conversation().messages;
        assert!(shown[0].reactions.is_empty() && !shown[0].pending);
    }

    #[test]
    fn replies_count_in_their_message_and_threads_list_them() {
        let mut f = fixture();
        let (root, reply) = (ObjectId::generate(), ObjectId::generate());
        let root_object = f.message(root, f.channel, "Question", f.user);
        f.store.apply_events(&[root_object], &[], 1).unwrap();
        let mut reply_object = f.message(reply, root, "Answer", f.other);
        reply_object.body["also_in_channel"] = json!(true);
        f.store.apply_events(&[reply_object], &[], 2).unwrap();
        let mine = ObjectId::generate();
        f.store
            .enqueue(actions::post(mine, root, &body("Thanks"), &[], false))
            .unwrap();

        let shown = f.conversation().messages;
        assert_eq!(
            shown.len(),
            2,
            "the question and the reply sent to the channel too"
        );
        assert_eq!(shown[0].replies, 2);
        assert_eq!(
            shown[0].repliers,
            vec![f.other.to_string(), f.user.to_string()]
        );
        assert!(shown[1].also_in_channel);

        let thread = f.store.thread_view(root, f.user).unwrap();
        assert_eq!(thread.root.unwrap().id, root.to_string());
        let replies: Vec<_> = thread
            .replies
            .iter()
            .map(|r| (r.id.clone(), r.pending))
            .collect();
        assert_eq!(
            replies,
            vec![(reply.to_string(), false), (mine.to_string(), true)]
        );

        // A reply posted to the channel too shows in it at once.
        let also = ObjectId::generate();
        f.store
            .enqueue(actions::post(also, root, &body("Also"), &[], true))
            .unwrap();
        assert!(
            f.conversation()
                .messages
                .iter()
                .any(|m| m.id == also.to_string())
        );
    }

    #[test]
    fn an_action_waits_for_the_change_before_it_on_its_object() {
        let mut f = fixture();
        let id = ObjectId::generate();
        f.store
            .enqueue(actions::post(id, f.channel, &body("Hi"), &[], false))
            .unwrap();
        f.store.enqueue(actions::react(id, "👍", true)).unwrap();
        let batch = f.store.next_batch().unwrap();
        assert_eq!(batch.len(), 1, "the reaction waits for the post");
        f.store.record_outcome(batch[0].id, &acted(4)).unwrap();
        let batch = f.store.next_batch().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].op, actions::react(id, "👍", true), "never rebased");

        // A refused post blocks what was built on it.
        let other = ObjectId::generate();
        f.store
            .enqueue(actions::post(other, f.channel, &body("No"), &[], false))
            .unwrap();
        f.store.enqueue(actions::pin(other, true)).unwrap();
        let post = f
            .store
            .next_batch()
            .unwrap()
            .into_iter()
            .find(|m| m.op.object() == other)
            .unwrap();
        f.store.record_outcome(post.id, &Outcome::NotFound).unwrap();
        let blocked = f
            .store
            .outbox()
            .unwrap()
            .into_iter()
            .any(|e| matches!(e.outcome, Some(Outcome::Blocked { by }) if by == post.id));
        assert!(blocked);
    }

    #[test]
    fn a_page_read_back_is_kept_until_a_snapshot_replaces_it() {
        let mut f = fixture();
        assert!(!f.conversation().at_start);
        let old = f.message(ObjectId::generate(), f.channel, "Old", f.other);
        let resyncs = f.store.resyncs().unwrap();
        let page = HistoryPage {
            objects: vec![old.clone()],
            annotations: vec![reaction(old.id, "👋", f.other)],
            start: true,
        };
        assert!(f.store.apply_history(f.channel, resyncs, &page).unwrap());
        let view = f.conversation();
        assert!(view.at_start);
        assert_eq!(view.messages[0].reactions[0].emoji, "👋");

        // A snapshot forgets it; a page fetched before the snapshot is not applied.
        let root = f.store.object(f.root).unwrap().unwrap();
        let channel = f.store.object(f.channel).unwrap().unwrap();
        f.store
            .begin_resync(Scope::Container(f.root), &[root, channel], &[])
            .unwrap();
        let view = f.conversation();
        assert!(!view.at_start && view.messages.is_empty());
        assert!(!f.store.apply_history(f.channel, resyncs, &page).unwrap());
        assert!(f.conversation().messages.is_empty());
    }

    #[test]
    fn a_window_shows_the_newest_messages_and_reaches_back_to_one_landed_on() {
        let mut f = fixture();
        let ids: Vec<ObjectId> = (0..10).map(|_| ObjectId::generate()).collect();
        let messages: Vec<Object> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| f.message(*id, f.channel, &format!("Message {i}"), f.other))
            .collect();
        let resyncs = f.store.resyncs().unwrap();
        let page = HistoryPage {
            objects: messages,
            annotations: Vec::new(),
            start: true,
        };
        assert!(f.store.apply_history(f.channel, resyncs, &page).unwrap());
        // A reply to the third message, sent to the channel too, after the eighth.
        let reply = ObjectId::generate();
        let mut reply_object = f.message(reply, ids[2], "Late answer", f.user);
        reply_object.body["also_in_channel"] = json!(true);
        f.store.apply_events(&[reply_object], &[], 2).unwrap();
        let shown = |view: &ConversationView| -> Vec<String> {
            view.messages.iter().map(|m| m.id.clone()).collect()
        };
        let name = |id: &ObjectId| id.to_string();

        let window = f
            .store
            .conversation_window(f.channel, f.user, Some(3), None)
            .unwrap();
        assert_eq!(
            shown(&window),
            vec![name(&ids[7]), name(&ids[8]), name(&ids[9]), name(&reply)],
            "the newest three, and the reply sent since the oldest of them"
        );
        assert!(window.older_held && !window.at_start);

        let landed = f
            .store
            .conversation_window(f.channel, f.user, Some(3), Some(ids[5]))
            .unwrap();
        assert_eq!(
            shown(&landed)[0],
            name(&ids[5]),
            "back to the one landed on"
        );
        assert_eq!(landed.messages.len(), 6);

        let all = f
            .store
            .conversation_window(f.channel, f.user, Some(20), None)
            .unwrap();
        assert_eq!(all.messages.len(), 11);
        assert!(!all.older_held && all.at_start);
        assert_eq!(
            all,
            f.conversation(),
            "a window wider than the conversation is all of it"
        );
    }
}
