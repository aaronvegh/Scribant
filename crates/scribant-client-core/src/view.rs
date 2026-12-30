//! What the UI sees: plain, serialisable views of the client's state (spec 9.1).
//!
//! The UI holds no security logic and no protocol code; it renders these. Each type derives
//! `ts_rs::TS`, and `@scribant/bridge` is generated from them, so the TypeScript types always
//! match. Ids are strings (hyphenated UUIDs), and times are RFC 3339 strings. Versions and
//! sequence numbers are sent as JSON numbers: they stay far below 2^53.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The org's directory (spec 5.6), as the server last sent it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryView {
    /// The org.
    pub org_id: String,
    /// Its name.
    pub org_name: String,
    /// The people the user can see.
    pub people: Vec<PersonView>,
    /// The groups the user can see. Mailboxes' audiences are not among them: they are in
    /// `mailboxes`.
    pub groups: Vec<GroupView>,
    /// The org's mailboxes, as addresses (decision 0065). Absent in a directory kept before Mail.
    #[serde(default)]
    pub mailboxes: Vec<MailboxView>,
    /// The groups the user belongs to, directly or through other groups.
    pub my_groups: Vec<String>,
    /// The user's org roles: owner, admin or auditor.
    pub my_org_roles: Vec<String>,
    /// The containers the user can view: spaces, and in later phases channels, folders and
    /// mailboxes.
    pub navigation: Vec<NavEntryView>,
    /// The org's home space and #home channel, once made (decision 0061). Absent in a
    /// directory kept before it was sent.
    #[serde(default)]
    pub home: Option<HomeView>,
    /// After how many days without connecting this device deletes what it holds of the org
    /// (spec 5.11, 10.2); none is never, and so is a directory kept before it was sent.
    #[serde(default)]
    pub wipe_days: Option<u32>,
    /// When the org's server ends, if it is a demo (decision 0198): this device then deletes
    /// what it holds of the org. None is never.
    #[serde(default)]
    pub ends_at: Option<String>,
    /// The org's main address, with no port (decision 0199): this device moves to it if it uses
    /// another. None says nothing, as from a server that does not send it.
    #[serde(default)]
    pub address: Option<String>,
}

/// The org's home: an open space named for the org, and its #home channel, which every member
/// is in and nobody leaves (decision 0061).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HomeView {
    /// The space.
    pub space: String,
    /// Its #home channel.
    pub channel: String,
}

impl DirectoryView {
    /// The org root's id: the navigation entry with no parent.
    #[must_use]
    pub fn root(&self) -> Option<&str> {
        self.navigation
            .iter()
            .find(|e| e.parent.is_none())
            .map(|e| e.id.as_str())
    }
}

/// A person in the directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PersonView {
    /// Their id.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Whether they are active; a disabled person is not.
    pub active: bool,
}

/// A group in the directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Whether it is All Members, which holds everyone in the org (decision 0061).
    #[serde(default)]
    pub everyone: bool,
}

/// A mailbox, as an address (decision 0065). Mail is addressed to its audience, the group the
/// platform keeps for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailboxView {
    /// Its audience: the principal mail to it is addressed to.
    pub audience: String,
    /// The mailbox object.
    pub id: String,
    /// A personal mailbox's user.
    pub user: Option<String>,
    /// A role mailbox's address, without the `@`.
    pub address: Option<String>,
    /// A role mailbox's display name.
    pub name: Option<String>,
    /// A role mailbox's linked group, whose members read it (decision 0066).
    #[serde(default)]
    pub group: Option<String>,
    /// For the user's own mailbox, its delegates; empty for any other (decision 0069).
    #[serde(default)]
    pub delegates: Vec<String>,
    /// A support mailbox's ticket key; `None` while support is off (decision 0103).
    #[serde(default)]
    pub ticket_key: Option<String>,
}

/// A container in the navigation tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NavEntryView {
    /// Its id.
    pub id: String,
    /// Its parent; none for the org root.
    pub parent: Option<String>,
    /// Its type, such as `coldline.space`.
    pub type_name: String,
    /// Its name.
    pub name: String,
    /// Its `kind` field, such as a channel's `open`, `private` or `announcement`. Absent in a
    /// directory kept before the server sent it (decision 0184).
    #[serde(default)]
    pub kind: Option<String>,
    /// Its lifecycle state, such as `archived`.
    #[serde(default)]
    pub lifecycle: Option<String>,
    /// Its version.
    #[ts(type = "number")]
    pub version: u64,
}

/// An object, with any of the user's changes that are not final yet applied on top
/// (spec 5.7: "shown straight away, marked as pending").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ObjectView {
    /// Its id.
    pub id: String,
    /// Its type, such as `coldline.space`.
    pub type_name: String,
    /// Its container.
    pub parent: Option<String>,
    /// The version the server last sent; 0 for an object created here and not yet sent.
    #[ts(type = "number")]
    pub version: u64,
    /// Live or trashed.
    pub state: ObjectState,
    /// Its content.
    #[ts(type = "Record<string, unknown>")]
    pub body: serde_json::Value,
    /// When it was created.
    pub created_at: String,
    /// When it last changed.
    pub modified_at: String,
    /// Whether grants flow down from its container; false for a restricted container
    /// (spec 4.10).
    pub inherits: bool,
    /// Whether what it inherits is capped at Commenter, as in an announcement channel
    /// (decision 0052).
    pub inherits_capped: bool,
    /// Whether some of what is shown is the user's own change, not yet final.
    pub pending: bool,
}

/// An annotation on an object (decision 0028), with the user's changes that are not final
/// shown on top.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationView {
    /// Its id; `None` for one set here that the server has not yet answered.
    pub id: Option<String>,
    /// Its kind, such as `coldline.reaction`.
    pub kind: String,
    /// The person it belongs to; `None` for a kind with one per object.
    pub holder: Option<String>,
    /// Tells apart several of one kind held by one holder; empty for a kind without keys.
    pub key: String,
    /// Its value.
    #[ts(type = "Record<string, unknown>")]
    pub value: serde_json::Value,
    /// The version the server last sent; 0 for one set here and not yet final.
    #[ts(type = "number")]
    pub version: u64,
    /// When it was last set, in RFC 3339.
    pub set_at: String,
    /// Who last set it.
    pub set_by: String,
    /// Whether what is shown is the user's own change, not yet final.
    pub pending: bool,
}

/// A notification (spec 8.6, decision 0033).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotificationView {
    /// Its id.
    pub id: String,
    /// The object it is about.
    pub object: String,
    /// What caused it: `mention`, `share` or `app`.
    pub trigger: String,
    /// The app that sent it, for `app`.
    pub app: Option<String>,
    /// Who caused it.
    pub actor: Option<String>,
    /// The app's title, for `app`.
    pub title: Option<String>,
    /// The app's text, for `app`.
    pub text: Option<String>,
    /// Whether it alerted when it arrived; not during quiet hours.
    pub alert: bool,
    /// Whether the user has read it.
    pub read: bool,
    /// When it was made, in RFC 3339.
    pub at: String,
    /// Whether what is shown is the user's own change, not yet final.
    pub pending: bool,
}

/// The user's notification level on a container (spec 8.6, decisions 0033 and 0078).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotificationLevelView {
    /// The level set on the container itself: `everything`, `mentions` or `nothing`; none if
    /// it follows the containers above it.
    pub level: Option<String>,
    /// The level it would follow: the nearest set above it, or `mentions` with none.
    pub inherited: String,
}

/// The user's notification settings in the org (spec 8.6, decision 0033).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettingsView {
    /// When quiet hours start, as `HH:MM`, or none.
    pub quiet_from: Option<String>,
    /// When they end.
    pub quiet_to: Option<String>,
    /// The user's time zone for quiet hours, such as `Europe/Oslo`; UTC if none.
    pub time_zone: Option<String>,
    /// Whether this device is muted: it raises no alerts.
    pub this_device_muted: bool,
}

/// How search results are ordered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SearchOrder {
    /// Best match first.
    #[default]
    Relevance,
    /// Most recently changed first.
    Newest,
}

/// A search, without its paging: what the search box and its filters ask (spec 8.6,
/// decision 0035). Saved and recent searches hold the same.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchQueryView {
    /// Words, all of which must match a title or text; the last may be the start of a word.
    pub text: String,
    /// Only these types, such as `coldline.space`, if any.
    pub types: Vec<String>,
    /// Only objects below this one, such as a space or channel.
    pub within: Option<String>,
    /// Only objects created by this person.
    pub author: Option<String>,
    /// Only objects changed at or after this moment, in RFC 3339.
    pub modified_from: Option<String>,
    /// Only objects changed before this moment, in RFC 3339.
    pub modified_to: Option<String>,
    /// Only objects with attachments.
    pub has_attachment: bool,
    /// Only objects in one of these lifecycle states, if any.
    pub states: Vec<String>,
    /// Include objects in the trash.
    pub include_trashed: bool,
    /// The order.
    pub order: SearchOrder,
}

/// Part of a result's snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SnippetSegmentView {
    /// The text.
    pub text: String,
    /// Whether it matched the search.
    pub highlighted: bool,
}

/// One search result: an object the user can view, as it is now on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SearchHitView {
    /// Its id.
    pub id: String,
    /// Its type, such as `coldline.space`.
    pub type_name: String,
    /// Its container.
    pub parent: Option<String>,
    /// Its ancestors, from the org root down.
    pub path: Vec<String>,
    /// Its title, if it has one.
    pub title: Option<String>,
    /// Where its text matched; empty if only its title did.
    pub snippet: Vec<SnippetSegmentView>,
    /// Live or trashed.
    pub state: ObjectState,
    /// Its lifecycle state, if its type has a lifecycle.
    pub lifecycle_state: Option<String>,
    /// Who created it.
    pub created_by: String,
    /// When it last changed, in RFC 3339.
    pub modified_at: String,
    /// Who last changed it.
    pub modified_by: String,
}

/// A page of search results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SearchPageView {
    /// The results.
    pub hits: Vec<SearchHitView>,
    /// Where the next page starts, if there may be more: pass it as `after`.
    pub next: Option<u32>,
}

/// A saved search (decision 0035).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearchView {
    /// Its id.
    pub id: String,
    /// The name the user gave it.
    pub name: String,
    /// What it searches for.
    pub query: SearchQueryView,
    /// Whether a change to it is still on its way to the server.
    pub pending: bool,
}

/// What a quick switcher entry opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SwitcherKind {
    /// A container from the user's navigation: a space, and later a channel, folder or mailbox.
    Container,
    /// A person.
    Person,
    /// A saved search.
    SavedSearch,
    /// Anything else whose title matched, found by the server.
    Object,
}

/// One quick switcher entry (spec 8.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SwitcherItemView {
    /// What it opens.
    pub kind: SwitcherKind,
    /// The id of the container, person, saved search or object.
    pub id: String,
    /// Its name or title.
    pub name: String,
    /// The object's type, for containers and objects.
    pub type_name: Option<String>,
    /// The object's container, for containers and objects.
    pub parent: Option<String>,
}

/// A grant on an object (spec 4.10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GrantView {
    /// Its id, to revoke it by.
    pub id: String,
    /// The object it is on.
    pub object: String,
    /// The person or group who holds it.
    pub principal: String,
    /// The role, such as `coldline.viewer`.
    pub role: String,
    /// Who granted it.
    pub granted_by: String,
    /// When, in RFC 3339.
    pub granted_at: String,
    /// When it lapses, if it does.
    pub expires_at: Option<String>,
    /// Why, if the granter said.
    pub reason: Option<String>,
    /// For an implicit grant, the field it comes from (spec 4.12, decision 0030). It cannot be
    /// revoked; changing the field changes it.
    pub field: Option<String>,
    /// For a grant from an attachment, the object the file is attached to (spec 4.5, decision
    /// 0031). It cannot be revoked; it goes with the attachment and follows that object's
    /// access.
    pub via: Option<String>,
}

/// A grant that reaches an object, for the sharing dialog (spec 4.10, decision 0109).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AccessView {
    /// The grant. Its `object` is where it comes from: the object itself, or a container it
    /// inherits from.
    pub grant: GrantView,
    /// Whether a container that caps what it inherits holds it to viewing and commenting.
    pub capped: bool,
}

/// One version of a file (spec 8.4, decision 0109).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FileVersionView {
    /// Its number, from 1.
    pub version: u32,
    /// The file's name when it was made.
    pub name: String,
    /// Its media type.
    pub media_type: String,
    /// Its size in bytes.
    #[ts(type = "number")]
    pub size: u64,
    /// Who made it, by uploading or restoring.
    pub by: String,
    /// When, in RFC 3339.
    pub at: String,
    /// The version it restored, if it was made that way.
    pub restored_from: Option<u32>,
    /// Whether it has a thumbnail.
    pub thumbnail: bool,
}

/// Where an object is in its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ObjectState {
    /// The normal state.
    Live,
    /// In the trash.
    Trashed,
}

/// One change in the outbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEntryView {
    /// The mutation's id.
    pub id: String,
    /// The object it changes.
    pub object: String,
    /// What it does: create, update, move, trash, restore, and so on.
    pub operation: String,
    /// Where it is.
    pub status: OutboxStatus,
    /// Why the server refused it, if it did.
    pub refusal: Option<Refusal>,
    /// The files it names that are still uploading, which it waits for (decision 0076).
    pub waiting_for: Vec<String>,
    /// When it was made.
    pub created_at: String,
}

/// Where a change in the outbox is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum OutboxStatus {
    /// Not yet answered: waiting to be sent, or sent with no answer yet.
    Pending,
    /// Applied by the server, and shown as final once the client has caught up to it.
    Committed,
    /// Refused. It is never sent again; the user discards it, or for a conflict, may send it
    /// again on top of the current version.
    Refused,
}

/// A refused change the core undid, and why (decision 0148).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UndoneView {
    /// The change's id.
    pub change: String,
    /// The object it was to.
    pub object: String,
    /// The change: an action's name, or the kind of mutation.
    pub operation: String,
    /// Why the server refused it.
    pub refusal: Refusal,
}

/// Why the server refused a change (spec 5.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Refusal {
    /// Someone else changed the same thing first.
    Conflict {
        /// The object as it is now, if the user can still view it.
        current: Option<ObjectView>,
    },
    /// The user lacks the permission.
    Denied {
        /// The verb they lack.
        verb: String,
    },
    /// The change broke the type's rules.
    Invalid {
        /// What is wrong.
        errors: Vec<String>,
    },
    /// The object no longer exists, or the user cannot see it.
    NotFound,
    /// An earlier change to the same object, which this one built on, was refused.
    Blocked {
        /// That change's id.
        by: String,
    },
    /// An app refused an action, and said why.
    Refused {
        /// Why, in the app's words.
        reason: String,
    },
}

/// How the account's connection is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionView {
    /// Connecting, or signing in.
    Connecting,
    /// Signed in, catching up from the cursor.
    CatchingUp,
    /// Signed in and live.
    Live,
    /// Not connected; trying again in `retryInSeconds`.
    Offline {
        /// Why the last attempt failed.
        reason: String,
        /// When the next attempt is.
        #[serde(rename = "retryInSeconds")]
        #[ts(type = "number")]
        retry_in_seconds: u64,
    },
    /// The server did not hold the pinned org key. The client will not connect to it, and
    /// the user should be told at once (spec 5.2).
    OrgKeyMismatch,
    /// The org approves each new device, and this one waits for an Owner or Admin (spec
    /// 10.2). It holds nothing of the org yet, and signs in by itself once approved.
    WaitingForApproval,
    /// The server refused this device's sign-in. It may have been revoked while offline.
    SignInRefused {
        /// What the server said.
        reason: String,
    },
}

/// One account, as the UI lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    /// The account's local id.
    pub id: String,
    /// The org's name.
    pub org_name: String,
    /// The fingerprint of the org's signing key, in lower-case hex: the same on every device
    /// of every member, so the UI derives the org's colour from it (decision 0044).
    pub org_fingerprint: String,
    /// The org address.
    pub host: String,
    /// The user's id.
    pub user: String,
    /// The user's name, as the directory gives it; empty until the directory arrives.
    pub user_name: String,
    /// This device's id.
    pub device: String,
    /// How the connection is doing.
    pub connection: ConnectionView,
    /// The last sequence number applied.
    #[ts(type = "number")]
    pub cursor: u64,
    /// Changes not yet final.
    #[ts(type = "number")]
    pub pending: u64,
    /// How far the device has got in taking a snapshot of the org, while one arrives
    /// (decision 0172); none otherwise.
    pub getting: Option<Getting>,
    /// When the org's server ends, if it is a demo (decision 0198).
    pub ends_at: Option<String>,
}

/// Whether a place a screen shows is on the device (decision 0184): a channel, folder, list
/// or object, which the device keeps once it has been opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HoldingView {
    /// Its name, from the directory or from what the device holds, if either names it.
    pub name: Option<String>,
    /// Whether it is here.
    pub state: HoldingState,
}

/// Whether a place is on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HoldingState {
    /// It is here, and kept up to date while online.
    Held,
    /// It is arriving: how much has come, and of how much once the server has said.
    #[serde(rename_all = "camelCase")]
    Getting {
        /// Objects received so far.
        #[ts(type = "number")]
        received: u64,
        /// How many there are, once the server has said.
        #[ts(type = "number | null")]
        total: Option<u64>,
    },
    /// It is not on the device, and the device is offline.
    Missing,
    /// The server refused it: the user cannot see it.
    Unavailable,
}

/// How far a snapshot has come (decision 0172).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Getting {
    /// Objects received so far.
    #[ts(type = "number")]
    pub received: u64,
    /// How many the snapshot holds, once the server has said.
    #[ts(type = "number | null")]
    pub total: Option<u64>,
}

/// An org found at an address, before enrolling (spec 5.2): what the user confirms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OrgPreview {
    /// The org address.
    pub host: String,
    /// The org's name.
    pub name: String,
    /// The org signing key's fingerprint, which the user compares with the one their admin
    /// gave them.
    pub fingerprint: String,
}

/// Where an upload is (spec 5.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum UploadStatus {
    /// Waiting for the server: the device is offline, or other uploads go first.
    Waiting,
    /// Being sent.
    Sending,
    /// Stopped: `error` says why. It can be tried again or cancelled.
    Failed,
}

/// How a text file is edited as a document (decision 0115).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TextFormat {
    /// Markdown: formatted, and written back as Markdown.
    Markdown,
    /// Plain text: a paragraph a line, written back as lines.
    Plain,
}

/// A text or Markdown file opened for editing as a document (decision 0115).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TextFileView {
    /// The file.
    pub file: String,
    /// The version the edit builds on.
    pub version: u32,
    /// Its name.
    pub name: String,
    /// How it is edited and written back.
    pub format: TextFormat,
    /// Its content as Scribant Rich Text.
    #[ts(type = "Record<string, unknown>")]
    pub content: serde_json::Value,
    /// Whether it holds Markdown a document cannot keep, which saving loses.
    pub unkept: bool,
}

/// How saving an edited text file went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TextSaved {
    /// Someone else's newer version, when nothing was saved because of it.
    pub newer: Option<u32>,
}

/// An upload from this device that has not finished (spec 5.9). Uploads resume after the
/// connection drops or the app restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UploadView {
    /// Its id on this device.
    pub id: String,
    /// The file's name.
    pub name: String,
    /// Its media type.
    pub media_type: String,
    /// Its size in bytes.
    #[ts(type = "number")]
    pub size: u64,
    /// How many bytes the server has.
    #[ts(type = "number")]
    pub sent: u64,
    /// The container it goes in, for a new file.
    pub parent: Option<String>,
    /// The file it is a new version of.
    pub file: Option<String>,
    /// For a file to attach, the id it will have (decision 0076).
    pub attachment: Option<String>,
    /// Where it is.
    pub status: UploadStatus,
    /// Why it stopped, when it has.
    pub error: Option<String>,
}

/// A file's content on this device, in the encrypted cache (spec 5.11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FileContentView {
    /// The file.
    pub file: String,
    /// The version.
    pub version: u32,
    /// Whether this is the thumbnail rather than the content.
    pub thumbnail: bool,
    /// The file's name at that version.
    pub name: String,
    /// The media type of the content.
    pub media_type: String,
    /// Its size in bytes.
    #[ts(type = "number")]
    pub size: u64,
}

/// Someone online in a watched container (decision 0032).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PresenceEntryView {
    /// The user.
    pub user: String,
    /// Whether they are using a device, rather than all of theirs being idle.
    pub active: bool,
}

/// Someone else's cursor in a watched document (decision 0108): Yjs relative positions,
/// base64-encoded, for the editor to decode with `Y.decodeRelativePosition`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CursorView {
    /// Whose.
    pub user: String,
    /// Where the selection starts.
    pub anchor: String,
    /// Where it ends, and the caret is.
    pub head: String,
}

/// A watched container's presence (spec 5.8): everyone online who can view it, and everyone
/// typing there, each in id order. In a document, everyone else's cursor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PresenceView {
    /// The container.
    pub container: String,
    /// Who is online.
    pub online: Vec<PresenceEntryView>,
    /// Who is typing.
    pub typing: Vec<String>,
    /// In a document, the cursors of everyone else who has it open, in the order of their
    /// users' ids (decision 0108).
    pub cursors: Vec<CursorView>,
}

/// Something changed; the UI reads again what it shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    /// An account's connection, cursor or counts changed.
    Account {
        /// The account.
        account: String,
    },
    /// The directory changed.
    Directory {
        /// The account.
        account: String,
    },
    /// Objects changed.
    Objects {
        /// The account.
        account: String,
    },
    /// The outbox changed.
    Outbox {
        /// The account.
        account: String,
    },
    /// The server refused a change that nothing shows refused, so it was undone and the
    /// server's version shows again (decision 0148). Nothing is shown to the person: this says
    /// what was undone and why, as the log does.
    Undone {
        /// The account.
        account: String,
        /// What was undone, and why.
        undone: UndoneView,
    },
    /// An upload advanced, finished, failed or was cancelled.
    Uploads {
        /// The account.
        account: String,
    },
    /// A watched container's presence changed, or is no longer known (offline), or the watch
    /// ended because the user can no longer view it.
    Presence {
        /// The account.
        account: String,
        /// The container.
        container: String,
    },
    /// Notifications arrived that should alert: unread, outside quiet hours, and this device
    /// not muted (decision 0033). One change covers everything that arrived together, so a
    /// burst after a reconnection is one alert.
    Notified {
        /// The account.
        account: String,
        /// How many arrived.
        count: u32,
        /// The newest of them, to show.
        latest: NotificationView,
    },
    /// A live query's result changed (spec 9.2).
    Live {
        /// The account.
        account: String,
        /// The watch, as `watch` returned it.
        watch: String,
        /// The new result.
        result: crate::live::LiveResult,
    },
    /// The appearance settings changed (decision 0046). They belong to the device, so this
    /// names no account.
    Appearance,
    /// The account was removed, and its local data wiped.
    AccountRemoved {
        /// The account.
        account: String,
        /// Why: `revoked` when the server revoked this device, `removed` when the user
        /// removed the account, `turnedDown` when the org did not approve this device,
        /// `withdrawn` when the user took back its request to join, `awayTooLong` when the
        /// device stayed away for longer than the org lets one (spec 5.11), and `demoEnded`
        /// when the org was a demo and its time came (decision 0198).
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::{HoldingState, HoldingView};

    /// Whether a place is on the device, as the UI reads it: the same lines the Mac's test
    /// reads (decision 0184).
    #[test]
    fn whether_a_place_is_here_is_written_as_the_ui_reads_it() {
        let lines = [
            (
                Some("releases"),
                HoldingState::Held,
                r#"{"name":"releases","state":{"kind":"held"}}"#,
            ),
            (
                Some("releases"),
                HoldingState::Getting {
                    received: 120,
                    total: Some(200),
                },
                r#"{"name":"releases","state":{"kind":"getting","received":120,"total":200}}"#,
            ),
            (
                None,
                HoldingState::Getting {
                    received: 0,
                    total: None,
                },
                r#"{"name":null,"state":{"kind":"getting","received":0,"total":null}}"#,
            ),
            (
                Some("Research"),
                HoldingState::Missing,
                r#"{"name":"Research","state":{"kind":"missing"}}"#,
            ),
            (
                None,
                HoldingState::Unavailable,
                r#"{"name":null,"state":{"kind":"unavailable"}}"#,
            ),
        ];
        for (name, state, line) in lines {
            let view = HoldingView {
                name: name.map(str::to_owned),
                state,
            };
            assert_eq!(serde_json::to_string(&view).unwrap(), line);
        }
    }
}
