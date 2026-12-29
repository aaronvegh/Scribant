//! Chat's list of conversations (spec 8.2, 9.6): what the Chat app's navigation shows.
//!
//! - The channels the user joined, by space, and their direct conversations, newest first.
//! - Those they starred, on top, out of their place below.
//! - For each, how many messages they have not read, and how many of those are about them:
//!   their unread notifications.
//! - The channels they could join, for browsing and jumping to.
//!
//! A conversation is read through a message, the user's `coldline.chat.read` annotation.
//! What came after it from other people is unread; system notices never are. A channel never
//! marked read counts from when the user joined it, and a direct conversation counts from its
//! start. The user's changes not yet final show at once: a star, a read mark, a channel joined,
//! left or made, a direct conversation opened, and a notification marked read.
//!
//! Its mentions are the user's unread notifications on its messages and their replies after the
//! read mark. A reply is never read by the conversation's mark, which only moves through its
//! messages; it is read when the user opens its thread, which marks its notifications read
//! (decision 0088).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::OptionalExtension;
use scribant_model::{Annotation, Object, ObjectId, PrincipalId, builtin, rich_text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use ts_rs::TS;

use crate::chat::{Pending, pending};
use crate::error::Result;
use crate::mutation::Op;
use crate::outbox::rfc3339;
use crate::store::{LocalStore, id_bytes, id_from, storage};

/// One conversation in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts the list shows about a conversation, not one state"
)]
pub struct ConversationEntry {
    /// Its id.
    pub id: String,
    /// `open`, `private` or `announcement` for a channel; `direct` for a direct conversation.
    pub kind: String,
    /// A channel's name; none for a direct conversation, which is named by its people.
    pub name: Option<String>,
    /// A channel's topic.
    pub topic: Option<String>,
    /// The space a channel is in.
    pub space: Option<String>,
    /// That space's name.
    pub space_name: Option<String>,
    /// A direct conversation's people other than the user; none when it is the user alone.
    pub participants: Vec<String>,
    /// Whether the user is in it: they joined it, or were added to a private channel they do not
    /// own (decision 0062); a direct conversation they are in always is.
    pub joined: bool,
    /// Whether the user starred it.
    pub starred: bool,
    /// Whether it is archived, and so read-only.
    pub archived: bool,
    /// Messages from other people the user has not read.
    #[ts(type = "number")]
    pub unread: u64,
    /// The user's unread notifications about it: mentions, direct messages and replies.
    #[ts(type = "number")]
    pub mentions: u64,
    /// The message the user has read it through, if they marked one.
    pub read_through: Option<String>,
    /// When its newest message was posted.
    pub last_message_at: Option<String>,
    /// Its newest message, as a list of conversations shows it under the name, as Messages
    /// does: none when it has none, or the device does not hold it.
    pub last: Option<LastMessage>,
    /// Whether one of the user's changes to it is not final yet.
    pub pending: bool,
}

/// A conversation's newest message, in brief: enough to show who said what last, and to mark
/// the conversation read through it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LastMessage {
    /// Its id.
    pub id: String,
    /// Who wrote it, or for a notice, who made it happen.
    pub author: String,
    /// The start of its words, on one line; empty for a notice, or a message of files alone.
    pub words: String,
    /// How many files it attaches.
    #[ts(type = "number")]
    pub files: u64,
    /// For a system notice, what happened: `joined`, `renamed`, and so on.
    pub notice: Option<String>,
    /// For a notice, the person or group it is about.
    pub notice_subject: Option<String>,
    /// For a notice, its text, such as a new name.
    pub notice_text: Option<String>,
}

/// How much of a message's words the list keeps.
const LAST_WORDS: usize = 160;

impl LastMessage {
    fn of(message: &Object) -> Self {
        let body = &message.body;
        let field = |name: &str| body.get(name).and_then(Value::as_str).map(str::to_owned);
        let words = body
            .get("body")
            .filter(|b| !b.is_null())
            .map(|b| {
                rich_text::plain_text(b)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(LAST_WORDS)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            id: message.id.to_string(),
            author: message.created_by.to_string(),
            words,
            files: u64::try_from(crate::attachments::ids_in(body).len()).unwrap_or(u64::MAX),
            notice: field("notice"),
            notice_subject: field("notice_subject"),
            notice_text: field("notice_text"),
        }
    }
}

/// A space's channels that the user joined.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SpaceSection {
    /// The space's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its channels, by name.
    pub channels: Vec<ConversationEntry>,
}

/// Chat's list of conversations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConversationList {
    /// What the user starred, by name, direct conversations after channels.
    pub starred: Vec<ConversationEntry>,
    /// The spaces where the user joined a channel, by name, with their other channels.
    pub spaces: Vec<SpaceSection>,
    /// Their other direct conversations, the newest message first.
    pub direct: Vec<ConversationEntry>,
    /// Channels they could join, not archived, by space and name.
    pub others: Vec<ConversationEntry>,
    /// Direct conversations started here that the people already had (spec 8.2): the id
    /// chosen, with the conversation it became, so what showed the first shows the second.
    pub moved: BTreeMap<String, String>,
}

/// The statement that counts a conversation's live messages past an id that others posted,
/// notices aside, `op` being `>` or `>=`: from the index `objects_unread` alone.
pub(crate) fn unread_sql(op: &str) -> String {
    format!(
        "SELECT count(*) FROM objects WHERE parent = ?1 AND type = ?2 AND state = 'live' \
         AND notice = 0 AND id {op} ?3 AND author != ?4"
    )
}

/// A conversation's newest live message, or notice when `?3` is 1, from the index
/// `objects_unread`: with every column before `id` fixed, one seek to the end. Without `notice`
/// fixed, SQLite read every message of the conversation to find the newest, 19 ms for Chat's
/// list in the large org.
const NEWEST_MESSAGE: &str = "SELECT max(id) FROM objects INDEXED BY objects_unread \
     WHERE parent = ?1 AND type = ?2 AND state = 'live' AND notice = ?3";

/// The lowest message id made at or after `at`: a `UUIDv7` begins with its time in milliseconds.
fn id_floor(at: OffsetDateTime) -> [u8; 16] {
    let millis = u64::try_from(at.unix_timestamp_nanos() / 1_000_000).unwrap_or(0);
    let mut bytes = [0; 16];
    if let Some(head) = bytes.get_mut(..6)
        && let Some(time) = millis.to_be_bytes().get(2..)
    {
        head.copy_from_slice(time);
    }
    bytes
}

/// When a message with this id was made, from its `UUIDv7`.
fn made_at(id: ObjectId) -> Option<String> {
    let (secs, nanos) = id.as_uuid().get_timestamp()?.to_unix();
    let at = i128::from(secs) * 1_000_000_000 + i128::from(nanos);
    OffsetDateTime::from_unix_timestamp_nanos(at)
        .ok()
        .map(rfc3339)
}

fn text(value: &Value, field: &str) -> Option<String> {
    value.get(field).and_then(Value::as_str).map(str::to_owned)
}

/// The user's own annotation of `kind` among `held`.
fn own<'a>(held: &'a [Annotation], kind: &str, user: PrincipalId) -> Option<&'a Annotation> {
    held.iter()
        .find(|a| a.kind.as_str() == kind && a.holder == Some(user))
}

/// Chat's list's conversations as last read, for one user (spec 9.4): each is read again only
/// once a write numbers it past what the list has seen (migration 21).
#[derive(Default)]
pub(crate) struct ChatListCache(RefCell<Option<Kept>>);

impl ChatListCache {
    /// Drops what it keeps, so the next list is made from nothing: for tests.
    #[cfg(test)]
    pub(crate) fn clear(&self) {
        self.0.borrow_mut().take();
    }
}

struct Kept {
    user: PrincipalId,
    /// The count of changes to Chat's conversations when they were read.
    seen: i64,
    held: HashMap<ObjectId, Held>,
}

/// A conversation as the store holds it.
struct Held {
    object: Object,
    annotations: Vec<Annotation>,
    newest: Option<ObjectId>,
    /// That message, in brief.
    last: Option<LastMessage>,
    /// Its unread count, and the floor it was counted from.
    unread: Option<(Bound, u64)>,
}

/// A live channel or direct conversation, by id.
const CONVERSATION: &str = "SELECT object FROM objects WHERE id = ?1 AND state = 'live' \
     AND type IN ('coldline.chat.channel', 'coldline.chat.direct')";

impl LocalStore {
    /// Chat's list of conversations for `user`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn conversation_list(&self, user: PrincipalId) -> Result<ConversationList> {
        let entries = self.outbox()?;
        let pending = pending(&entries);
        let mentions = self.unread_notifications(user)?;
        // The device keeps only some of the org (decision 0184): the directory names the
        // spaces, and the channels it does not hold.
        let navigation = self.directory()?.map(|d| d.navigation).unwrap_or_default();
        let mut spaces: HashMap<ObjectId, String> = navigation
            .iter()
            .filter(|e| e.type_name == builtin::space().as_str())
            .filter_map(|e| Some((e.id.parse().ok()?, e.name.clone())))
            .collect();
        spaces.extend(
            self.objects_of_type(builtin::space().as_str())?
                .into_iter()
                .map(|s| (s.id, text(&s.body, "name").unwrap_or_default())),
        );

        let mut list = ConversationList {
            starred: Vec::new(),
            spaces: Vec::new(),
            direct: Vec::new(),
            others: Vec::new(),
            moved: self
                .moved()?
                .into_iter()
                .map(|(from, to)| (from.to_string(), to.to_string()))
                .collect(),
        };
        let mut by_space: BTreeMap<(String, String), Vec<ConversationEntry>> = BTreeMap::new();
        // Taken out while the list is made, so that a failure leaves none, and the next pass
        // reads every conversation again.
        let kept = self.chat_list.0.borrow_mut().take();
        let mut kept = self.kept_conversations(kept, user)?;
        let mut order: Vec<&mut Held> = kept.held.values_mut().collect();
        // Channels, then direct conversations, each oldest first.
        order.sort_by_key(|h| {
            let direct = h.object.type_ref.name == builtin::chat_direct();
            (direct, h.object.created_at, h.object.id)
        });
        // A channel of an archived space is archived with it (spec 10.1): read and not
        // written, and out of the list unless it is looked for.
        let stored = self.archived_spaces()?;
        let shelved = |mut entry: ConversationEntry| {
            let space = entry
                .space
                .as_deref()
                .and_then(|s| s.parse::<ObjectId>().ok());
            entry.archived |= space.is_some_and(|s| stored.contains(&s));
            entry
        };
        let mut shown = Vec::with_capacity(order.len());
        for held in order {
            shown.push(held.object.id);
            let entry = self.conversation_entry(held, user, &spaces, &mentions, &pending)?;
            place(&mut list, &mut by_space, shelved(entry));
        }
        // One read inside a transaction is not kept: what it read, and the count, may yet be
        // undone.
        if self.conn.is_autocommit() {
            *self.chat_list.0.borrow_mut() = Some(kept);
        }
        for entry in to_join(&navigation, &spaces, &pending, &mut shown) {
            place(&mut list, &mut by_space, shelved(entry));
        }
        for entry in posting(&pending, user, &spaces, &shown) {
            place(&mut list, &mut by_space, entry);
        }

        list.spaces = by_space
            .into_iter()
            .map(|((name, id), mut channels)| {
                channels.sort_by(|a, b| a.name.cmp(&b.name));
                SpaceSection { id, name, channels }
            })
            .collect();
        list.starred
            .sort_by(|a, b| (a.kind == "direct", &a.name).cmp(&(b.kind == "direct", &b.name)));
        list.direct
            .sort_by(|a, b| b.last_message_at.cmp(&a.last_message_at));
        list.others
            .sort_by(|a, b| (&a.space_name, &a.name).cmp(&(&b.space_name, &b.name)));
        Ok(list)
    }

    /// Chat's conversations as `kept` holds them, with those changed since read again; all of
    /// them when it holds none, or holds them for another user.
    fn kept_conversations(&self, kept: Option<Kept>, user: PrincipalId) -> Result<Kept> {
        let now: i64 = self
            .conn
            .prepare_cached("SELECT n FROM changed WHERE area = 'chat'")
            .and_then(|mut s| s.query_row([], |r| r.get(0)))
            .map_err(storage)?;
        // A count gone back is a store not as it was read: every conversation is read again.
        let Some(mut kept) = kept.filter(|k| k.user == user && k.seen <= now) else {
            let mut held = HashMap::new();
            for kind in [builtin::chat_channel(), builtin::chat_direct()] {
                for object in self.objects_of_type(kind.as_str())? {
                    held.insert(object.id, self.held_conversation(object)?);
                }
            }
            return Ok(Kept {
                user,
                seen: now,
                held,
            });
        };
        if now != kept.seen {
            let changed: Vec<Vec<u8>> = self
                .conn
                .prepare_cached("SELECT conversation FROM chat_changed WHERE n > ?1")
                .and_then(|mut s| {
                    s.query_map([kept.seen], |r| r.get(0))?
                        .collect::<rusqlite::Result<_>>()
                })
                .map_err(storage)?;
            for bytes in changed {
                let id = id_from(&bytes)?;
                let json: Option<String> = self
                    .conn
                    .prepare_cached(CONVERSATION)
                    .and_then(|mut s| s.query_row([bytes], |r| r.get(0)).optional())
                    .map_err(storage)?;
                match json {
                    Some(json) => {
                        let object = serde_json::from_str(&json).map_err(storage)?;
                        kept.held.insert(id, self.held_conversation(object)?);
                    }
                    None => {
                        kept.held.remove(&id);
                    }
                }
            }
            kept.seen = now;
        }
        Ok(kept)
    }

    /// What the list keeps of a conversation, its unread count aside.
    fn held_conversation(&self, object: Object) -> Result<Held> {
        let newest = self.newest_message(object.id)?;
        let last = match newest {
            Some(id) => self.object(id)?.as_ref().map(LastMessage::of),
            None => None,
        };
        Ok(Held {
            annotations: self.annotations(object.id)?,
            newest,
            last,
            unread: None,
            object,
        })
    }

    /// One conversation as the list shows it.
    fn conversation_entry(
        &self,
        kept: &mut Held,
        user: PrincipalId,
        spaces: &HashMap<ObjectId, String>,
        mentions: &[(ObjectId, Vec<ObjectId>)],
        pending: &[Pending<'_>],
    ) -> Result<ConversationEntry> {
        let object = &kept.object;
        let held = &kept.annotations;
        let direct = object.type_ref.name == builtin::chat_direct();
        let membership = own(held, builtin::chat_membership().as_str(), user);
        let kind = if direct {
            "direct".to_owned()
        } else {
            text(&object.body, "kind").unwrap_or_else(|| "open".to_owned())
        };
        // In a private channel, being added is being in it (decision 0062). Anyone but its
        // owner sees one only through a grant on it, which makes them a member (spec 8.2); its
        // owner sees it in any case, so for them joining decides, as elsewhere.
        let added = kind == "private" && object.owner != user;
        let mut entry = ConversationEntry {
            id: object.id.to_string(),
            kind,
            name: (!direct).then(|| text(&object.body, "name")).flatten(),
            topic: text(&object.body, "topic").filter(|t| !t.is_empty()),
            space: object.parent.filter(|_| !direct).map(|p| p.to_string()),
            space_name: object
                .parent
                .filter(|_| !direct)
                .and_then(|p| spaces.get(&p).cloned()),
            participants: participants(&object.body, user),
            joined: direct || added || membership.is_some(),
            starred: own(held, builtin::chat_starred().as_str(), user).is_some(),
            archived: object.lifecycle_state.as_deref() == Some("archived"),
            unread: 0,
            mentions: 0,
            read_through: own(held, builtin::chat_read().as_str(), user)
                .and_then(|a| text(&a.value, "through")),
            last_message_at: kept.newest.and_then(made_at),
            last: kept.last.clone(),
            pending: false,
        };
        overlay(&mut entry, object.id, pending);
        let floor = floor(entry.read_through.as_deref(), direct, membership);
        if entry.joined {
            entry.unread = match kept.unread {
                Some((counted, unread)) if counted == floor => unread,
                _ => {
                    let unread = self.unread(object.id, user, floor)?;
                    kept.unread = Some((floor, unread));
                    unread
                }
            };
            entry.mentions = mentions
                .iter()
                .filter(|(message, path)| path.contains(&object.id) && floor.below(*message))
                .count()
                .try_into()
                .unwrap_or(u64::MAX);
        }
        Ok(entry)
    }

    /// The id of a conversation's newest live message.
    fn newest_message(&self, conversation: ObjectId) -> Result<Option<ObjectId>> {
        let mut statement = self.conn.prepare_cached(NEWEST_MESSAGE).map_err(storage)?;
        let mut newest: Option<Vec<u8>> = None;
        for notice in [0, 1] {
            let found: Option<Vec<u8>> = statement
                .query_row(
                    rusqlite::params![
                        id_bytes(conversation),
                        builtin::chat_message().as_str(),
                        notice
                    ],
                    |r| r.get(0),
                )
                .map_err(storage)?;
            newest = newest.max(found);
        }
        newest.map(|b| crate::store::id_from(&b)).transpose()
    }

    /// How many of a conversation's messages past `floor` other people posted, notices aside,
    /// counted from the index `objects_unread` alone (spec 9.4).
    fn unread(&self, conversation: ObjectId, user: PrincipalId, floor: Bound) -> Result<u64> {
        let (op, bytes) = match floor {
            Bound::After(b) => (">", b),
            Bound::From(b) => (">=", b),
        };
        let sql = unread_sql(op);
        let count: i64 = self
            .conn
            .prepare_cached(&sql)
            .and_then(|mut s| {
                s.query_row(
                    rusqlite::params![
                        id_bytes(conversation),
                        builtin::chat_message().as_str(),
                        bytes,
                        user.to_string()
                    ],
                    |r| r.get(0),
                )
            })
            .map_err(storage)?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// The objects of the user's unread notifications, each with what it is in.
    pub(crate) fn unread_notifications(
        &self,
        user: PrincipalId,
    ) -> Result<Vec<(ObjectId, Vec<ObjectId>)>> {
        let kind = builtin::notification();
        let unread = |value: &Value| value.get("read") != Some(&Value::Bool(true));
        // Notifications the user marked read or cleared here, not yet final: shown as they will
        // be, so a count falls as soon as they read.
        let changing: BTreeSet<ObjectId> = self
            .outbox()?
            .iter()
            .filter(|e| match &e.mutation.op {
                Op::Annotate { kind: k, .. } | Op::ClearAnnotation { kind: k, .. } => {
                    k.as_str() == kind.as_str()
                }
                _ => false,
            })
            .map(|e| e.mutation.op.object())
            .collect();
        let mine = user.to_string();
        let mut found = Vec::new();
        let mut objects: Vec<ObjectId> = Vec::new();
        for n in self.annotations_of_kind(kind.as_str())? {
            if n.holder != Some(user) {
                continue;
            }
            let shown = if changing.contains(&n.object) {
                self.annotations_view(n.object, user)?.iter().any(|a| {
                    a.kind == kind.as_str()
                        && a.holder.as_deref() == Some(mine.as_str())
                        && a.key == n.key
                        && unread(&a.value)
                })
            } else {
                unread(&n.value)
            };
            if shown {
                objects.push(n.object);
            }
        }
        for id in objects {
            if let Some(object) = self.object(id)? {
                found.push((object.id, object.path));
            }
        }
        Ok(found)
    }

    /// Where `conversation`'s unread messages begin for `user`: after their read mark, with
    /// their change to it not yet final, or else from when they joined it.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub(crate) fn read_floor(
        &self,
        conversation: &Object,
        user: PrincipalId,
        pending: &[Pending<'_>],
    ) -> Result<Bound> {
        let held = self.annotations(conversation.id)?;
        let mut through =
            own(&held, builtin::chat_read().as_str(), user).and_then(|a| text(&a.value, "through"));
        for p in pending {
            if !p.refused
                && p.name == "conversation.read"
                && p.id("conversation") == Some(conversation.id)
            {
                through = text(p.input, "through");
            }
        }
        Ok(floor(
            through.as_deref(),
            conversation.type_ref.name == builtin::chat_direct(),
            own(&held, builtin::chat_membership().as_str(), user),
        ))
    }
}

/// Unread from the mark; for a channel never marked, from when the user joined, or from its start
/// in a private channel they were added to; in a direct conversation, from its start.
fn floor(read_through: Option<&str>, direct: bool, membership: Option<&Annotation>) -> Bound {
    match read_through.and_then(|t| t.parse().ok()) {
        Some(through) => Bound::After(id_bytes(through)),
        None if direct => Bound::From([0; 16]),
        None => Bound::From(membership.map_or([0; 16], |m| id_floor(m.set_at))),
    }
}

/// Where unread messages begin: after the one read through, or from a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bound {
    After([u8; 16]),
    From([u8; 16]),
}

impl Bound {
    /// Whether `id` is past the bound.
    pub(crate) fn below(self, id: ObjectId) -> bool {
        let id = id_bytes(id);
        match self {
            Self::After(b) => id > b,
            Self::From(b) => id >= b,
        }
    }
}

/// A direct conversation's people other than `user`.
fn participants(body: &Value, user: PrincipalId) -> Vec<String> {
    let me = user.to_string();
    body.get("participants")
        .and_then(Value::as_array)
        .map(|people| {
            people
                .iter()
                .filter_map(Value::as_str)
                .filter(|p| *p != me)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Shows the user's changes to a conversation not yet final.
fn overlay(entry: &mut ConversationEntry, id: ObjectId, pending: &[Pending<'_>]) {
    for p in pending {
        if p.refused {
            continue;
        }
        let on = p.id("conversation").or_else(|| p.id("channel")) == Some(id);
        if !on {
            continue;
        }
        match p.name {
            "conversation.star" => entry.starred = true,
            "conversation.unstar" => entry.starred = false,
            "conversation.read" => entry.read_through = text(p.input, "through"),
            "channel.join" => entry.joined = true,
            "channel.leave" => entry.joined = false,
            _ => continue,
        }
        entry.pending = true;
    }
}

/// Channels made and direct conversations opened that the client does not hold yet.
fn posting(
    pending: &[Pending<'_>],
    user: PrincipalId,
    spaces: &HashMap<ObjectId, String>,
    shown: &[ObjectId],
) -> Vec<ConversationEntry> {
    let mut made = Vec::new();
    for p in pending {
        let Some(id) = p.id("id") else { continue };
        if p.refused
            || shown.contains(&id)
            || made
                .iter()
                .any(|e: &ConversationEntry| e.id == id.to_string())
        {
            continue;
        }
        let (kind, space) = match p.name {
            "channel.create" => (
                text(p.input, "kind").unwrap_or_else(|| "open".to_owned()),
                p.id("space"),
            ),
            "direct.open" => ("direct".to_owned(), None),
            _ => continue,
        };
        made.push(ConversationEntry {
            id: id.to_string(),
            name: text(p.input, "name"),
            topic: text(p.input, "topic").filter(|t| !t.is_empty()),
            space: space.map(|s| s.to_string()),
            space_name: space.and_then(|s| spaces.get(&s).cloned()),
            participants: participants(p.input, user),
            joined: true,
            starred: false,
            archived: false,
            unread: 0,
            mentions: 0,
            read_through: None,
            last_message_at: None,
            last: None,
            pending: true,
            kind,
        });
    }
    made
}

/// Puts an entry in its place in the list.
/// The channels in the directory that the device does not hold, which the user has not joined:
/// they are kept once joined or opened (decision 0184). Their topics come when they are.
fn to_join(
    navigation: &[crate::view::NavEntryView],
    spaces: &HashMap<ObjectId, String>,
    pending: &[Pending<'_>],
    shown: &mut Vec<ObjectId>,
) -> Vec<ConversationEntry> {
    let mut found = Vec::new();
    for e in navigation {
        if e.type_name != builtin::chat_channel().as_str() {
            continue;
        }
        let Ok(id) = e.id.parse::<ObjectId>() else {
            continue;
        };
        if shown.contains(&id) {
            continue;
        }
        shown.push(id);
        let space = e.parent.as_deref().and_then(|p| p.parse::<ObjectId>().ok());
        let mut entry = ConversationEntry {
            id: e.id.clone(),
            kind: e.kind.clone().unwrap_or_else(|| "open".to_owned()),
            name: Some(e.name.clone()),
            topic: None,
            space: e.parent.clone(),
            space_name: space.and_then(|s| spaces.get(&s).cloned()),
            participants: Vec::new(),
            joined: false,
            starred: false,
            archived: e.lifecycle.as_deref() == Some("archived"),
            unread: 0,
            mentions: 0,
            read_through: None,
            last_message_at: None,
            last: None,
            pending: false,
        };
        overlay(&mut entry, id, pending);
        found.push(entry);
    }
    found
}

fn place(
    list: &mut ConversationList,
    by_space: &mut BTreeMap<(String, String), Vec<ConversationEntry>>,
    entry: ConversationEntry,
) {
    if !entry.joined {
        if !entry.archived {
            list.others.push(entry);
        }
    } else if entry.starred {
        list.starred.push(entry);
    } else if entry.kind == "direct" {
        list.direct.push(entry);
    } else {
        let key = (
            entry.space_name.clone().unwrap_or_default(),
            entry.space.clone().unwrap_or_default(),
        );
        by_space.entry(key).or_default().push(entry);
    }
}
