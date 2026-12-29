//! The host's side of the SDK: what the server implements for each call.
//!
//! An app never implements [`Host`]: the server does, once per call, bound to the call's user,
//! org and app. Each method checks the user's permissions and the app's scopes before it does
//! anything. The trait is object-safe, so that the same app code runs against the native host
//! now and the WebAssembly host's bindings in Phase 2.

use std::collections::BTreeSet;

use futures::future::BoxFuture;
use scribant_model::{
    Annotation, AnnotationId, EmailAddress, GrantId, LinkType, Namespace, Object, ObjectId, OrgId,
    PrincipalId, Query, QueryPage, RoleName, TypeName,
};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::Result;
use crate::{
    Children, Contact, Grant, Group, Home, Linked, Mailbox, MailboxChange, Person, SettingKey,
};

/// Who and where a call is (spec 7.3, `context`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    /// The org.
    pub org: OrgId,
    /// The app making the call, by its id.
    pub app: Namespace,
    /// The user it acts for.
    pub user: PrincipalId,
    /// The user's org roles: `owner`, `admin`, `auditor`.
    pub org_roles: BTreeSet<String>,
    /// This call's id, for logs.
    pub request: Uuid,
    /// The time of this call, by the server's clock. Apps read the time only here, never from
    /// the system (decision 0071).
    pub now: OffsetDateTime,
}

/// A new object, as an app asks for it.
#[derive(Debug, Clone, PartialEq)]
pub struct NewObject {
    /// Its id, if the app chooses it: a `UUIDv7` not used yet, such as one a client chose so
    /// that sending again makes it once. The host chooses one otherwise.
    pub id: Option<ObjectId>,
    /// Its type.
    pub type_name: TypeName,
    /// Its container.
    pub parent: ObjectId,
    /// Its body, valid against the type.
    pub body: Value,
    /// Its owner, if not the user.
    pub owner: Option<PrincipalId>,
    /// Whether grants flow down from the parent; true unless it is a restricted container.
    pub inherits: bool,
    /// Whether what it inherits is capped at Commenter, as an announcement channel's is
    /// (decision 0052). Needs `inherits`.
    pub inherits_capped: bool,
    /// A classification label, if any.
    pub classification: Option<String>,
    /// A retention class, if any.
    pub retention_class: Option<String>,
}

impl NewObject {
    /// A new object of `type_name` in `parent`, with `body`, owned by the user, inheriting.
    #[must_use]
    pub const fn new(type_name: TypeName, parent: ObjectId, body: Value) -> Self {
        Self {
            id: None,
            type_name,
            parent,
            body,
            owner: None,
            inherits: true,
            inherits_capped: false,
            classification: None,
            retention_class: None,
        }
    }
}

/// Why a message notifies someone (decision 0053). Each reaches a person unless they have
/// silenced the conversation, except [`Reason::Activity`], which reaches only those who asked
/// to hear of everything there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// `@here` or `@channel`.
    Mention,
    /// A direct message to them.
    Message,
    /// A reply in a thread they take part in.
    Reply,
    /// A new message in a conversation they follow.
    Activity,
    /// New mail addressed to them (decision 0066).
    Mail,
}

/// The most delegates a personal mailbox has (decision 0066).
pub const MAX_DELEGATES: usize = 20;

/// What an app tells the user it acts for, as they asked (decision 0056).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Remind {
    /// A reminder they set fell due.
    Reminder,
    /// Something they scheduled could not be done, such as a message to send later.
    NotSent,
}

/// People to tell about a new message, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audience {
    /// Why.
    pub reason: Reason,
    /// People, or groups for their members: at most 1,000.
    pub principals: Vec<PrincipalId>,
}

/// A new message, as an app posts it (decision 0053).
#[derive(Debug, Clone, PartialEq)]
pub struct NewMessage {
    /// Its id, chosen by the client, so that posting it again posts it once.
    pub id: ObjectId,
    /// Its type: one of the app's message types.
    pub type_name: TypeName,
    /// The conversation, or the message it replies to.
    pub parent: ObjectId,
    /// Its body, valid against the type.
    pub body: Value,
    /// Who to tell, beyond the people and groups its body mentions, in order: a person is
    /// told once, for the first reason that names them.
    pub audiences: Vec<Audience>,
    /// For mail: mark it for each person it reaches who asked to be acted for, so that the
    /// app is called for them (decision 0067).
    pub deliver: bool,
}

/// What the server provides for one call. See the module's documentation.
#[allow(
    missing_docs,
    reason = "each method is documented on the interface that calls it"
)]
pub trait Host: Send + Sync {
    fn context(&self) -> &Context;

    fn get(&self, id: ObjectId) -> BoxFuture<'_, Result<Object>>;
    fn children(
        &self,
        parent: ObjectId,
        include_trashed: bool,
        after: Option<ObjectId>,
        limit: u32,
    ) -> BoxFuture<'_, Result<Children>>;
    fn query(&self, query: Query) -> BoxFuture<'_, Result<QueryPage<Object>>>;
    fn create(&self, new: NewObject) -> BoxFuture<'_, Result<Object>>;
    fn update(
        &self,
        id: ObjectId,
        base: u64,
        patch: Map<String, Value>,
    ) -> BoxFuture<'_, Result<Object>>;
    fn move_to(&self, id: ObjectId, base: u64, parent: ObjectId) -> BoxFuture<'_, Result<Object>>;
    fn trash(&self, id: ObjectId, base: u64) -> BoxFuture<'_, Result<Object>>;
    fn restore(&self, id: ObjectId, base: u64) -> BoxFuture<'_, Result<Object>>;
    fn transition(&self, id: ObjectId, base: u64, to: String) -> BoxFuture<'_, Result<Object>>;
    fn verbs(&self, id: ObjectId) -> BoxFuture<'_, Result<BTreeSet<String>>>;
    fn direct_container(&self) -> BoxFuture<'_, Result<Object>>;

    fn link(
        &self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> BoxFuture<'_, Result<scribant_model::Link>>;
    fn unlink(
        &self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> BoxFuture<'_, Result<bool>>;
    fn outgoing(&self, source: ObjectId) -> BoxFuture<'_, Result<Vec<Linked>>>;
    fn backlinks(&self, target: ObjectId) -> BoxFuture<'_, Result<Vec<Linked>>>;

    fn grants(&self, object: ObjectId) -> BoxFuture<'_, Result<Vec<Grant>>>;
    fn grant(
        &self,
        object: ObjectId,
        principal: PrincipalId,
        role: RoleName,
        expires_at: Option<OffsetDateTime>,
        reason: Option<String>,
    ) -> BoxFuture<'_, Result<Grant>>;
    fn revoke(&self, object: ObjectId, grant: GrantId) -> BoxFuture<'_, Result<()>>;

    fn people(&self) -> BoxFuture<'_, Result<Vec<Person>>>;
    fn groups(&self) -> BoxFuture<'_, Result<Vec<Group>>>;
    fn home(&self) -> BoxFuture<'_, Result<Option<Home>>>;
    fn group_members(&self, group: PrincipalId) -> BoxFuture<'_, Result<Vec<PrincipalId>>>;
    fn is_member(&self, principal: PrincipalId, group: PrincipalId) -> BoxFuture<'_, Result<bool>>;
    fn find_contact(
        &self,
        address: EmailAddress,
        name: Option<String>,
    ) -> BoxFuture<'_, Result<Contact>>;
    fn contacts(&self, ids: Vec<PrincipalId>) -> BoxFuture<'_, Result<Vec<Contact>>>;

    fn annotate(
        &self,
        object: ObjectId,
        kind: TypeName,
        key: String,
        value: Value,
    ) -> BoxFuture<'_, Result<Annotation>>;
    fn clear_annotation(
        &self,
        object: ObjectId,
        kind: TypeName,
        key: String,
        holder: Option<PrincipalId>,
    ) -> BoxFuture<'_, Result<Option<AnnotationId>>>;
    fn annotations(&self, object: ObjectId) -> BoxFuture<'_, Result<Vec<Annotation>>>;

    fn setting(&self, key: String) -> BoxFuture<'_, Result<Option<Value>>>;
    fn set_setting(&self, key: String, value: Value, secret: bool) -> BoxFuture<'_, Result<()>>;
    fn delete_setting(&self, key: String) -> BoxFuture<'_, Result<bool>>;
    fn setting_keys(&self) -> BoxFuture<'_, Result<Vec<SettingKey>>>;

    fn notify(
        &self,
        object: ObjectId,
        recipients: Vec<PrincipalId>,
        title: String,
        text: Option<String>,
    ) -> BoxFuture<'_, Result<()>>;

    fn remind(&self, object: ObjectId, remind: Remind) -> BoxFuture<'_, Result<()>>;

    fn post(&self, message: NewMessage) -> BoxFuture<'_, Result<Object>>;
    fn online(&self, conversation: ObjectId) -> BoxFuture<'_, Result<Vec<PrincipalId>>>;

    fn mail_container(&self) -> BoxFuture<'_, Result<Object>>;
    fn mailbox(&self, user: PrincipalId) -> BoxFuture<'_, Result<Mailbox>>;
    fn mailboxes(&self) -> BoxFuture<'_, Result<Vec<Mailbox>>>;
    fn mailbox_at(&self, address: EmailAddress) -> BoxFuture<'_, Result<Option<Mailbox>>>;
    fn outside_address(&self, mailbox: ObjectId) -> BoxFuture<'_, Result<Option<EmailAddress>>>;
    fn create_mailbox(
        &self,
        address: String,
        name: String,
        group: PrincipalId,
    ) -> BoxFuture<'_, Result<Mailbox>>;
    fn update_mailbox(
        &self,
        mailbox: ObjectId,
        change: MailboxChange,
    ) -> BoxFuture<'_, Result<Object>>;
    fn set_delegates(
        &self,
        mailbox: ObjectId,
        delegates: Vec<PrincipalId>,
    ) -> BoxFuture<'_, Result<Vec<PrincipalId>>>;
    fn receipt(&self, item: ObjectId) -> BoxFuture<'_, Result<bool>>;
}
