//! What can go wrong in the store.

use scribant_authz::{GrantRefusal, RoleError};
use scribant_model::{
    BodyErrors, DeclError, FieldName, GrantId, Object, ObjectId, PrincipalId, RegistryError,
    RoleName, State, TypeName, TypeRef,
};

/// An error from a store operation.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// PostgreSQL refused or failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A migration failed.
    #[error("migration failed: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// The store's database role could bypass row-level security, so org isolation would not hold.
    #[error(
        "refusing to run as database role `{0}`: it is a superuser or has BYPASSRLS, which would skip org isolation (spec 6.5)"
    )]
    UnsafeRole(String),
    /// No org with this id is visible.
    #[error("no such org")]
    OrgNotFound,

    /// No parked job with this id in the org (spec 6.4).
    #[error("no parked job {0}")]
    NoSuchJob(crate::jobs::JobId),

    /// A job ran before its work was due; it is tried again later.
    #[error("the job is not due yet")]
    JobNotDue,
    /// The host name is already used by another org.
    #[error("the host name `{0}` is already in use")]
    HostTaken(String),
    /// A newer release has taken something from the database that this one needs.
    #[error(
        "the database is newer than this server: it needs Scribant {0} or later. Restore the backup taken before the upgrade, or install that version"
    )]
    DatabaseTooNew(String),
    /// The org has no such host name.
    #[error("the org has no host name `{0}`")]
    HostNotFound(String),
    /// The host name is the org's main address, which it cannot be without.
    #[error("`{0}` is the org's main address: move the org to another first")]
    HostIsMain(String),
    /// Devices still sign in at the host name.
    #[error("{devices} device(s) still use `{host}`, and would have to be enrolled again")]
    HostInUse {
        /// The host name.
        host: String,
        /// How many devices signed in there last.
        devices: u64,
    },
    /// No object with this id in the org.
    #[error("no object {0}")]
    NotFound(ObjectId),
    /// The type is not registered in this org.
    #[error("unknown type `{0}`")]
    UnknownType(String),
    /// A type declaration was refused.
    #[error(transparent)]
    Declaration(#[from] DeclError),
    /// A type could not be registered.
    #[error(transparent)]
    Registry(#[from] RegistryError),
    /// The body does not match its type.
    #[error(transparent)]
    Body(#[from] BodyErrors),
    /// No kind of annotation by this name is registered (decision 0028).
    #[error("`{0}` is not a registered kind of annotation")]
    UnknownKind(String),
    /// The annotation is not allowed here, or its key or holder is wrong (decision 0028).
    #[error("{0}")]
    AnnotationRefused(String),
    /// A query is not allowed: a field that is not indexed, a value of the wrong kind, or a bad
    /// page size or cursor (spec 7.3).
    #[error("{0}")]
    QueryRefused(String),
    /// A plugin setting is not allowed: a bad key, or too much stored (spec 7.9).
    #[error("{0}")]
    SettingRefused(String),
    /// A policy cannot be set to this value (spec 10.2).
    #[error("{0}")]
    PolicyRefused(String),
    /// A link is not allowed, such as one from an object to itself.
    #[error("{0}")]
    LinkRefused(String),
    /// A link preview could not be kept (decision 0055).
    #[error("{0}")]
    PreviewRefused(String),

    /// A document session's request was refused: the object is not a collaborative document,
    /// or an update is not one (decision 0107).
    #[error("document refused: {0}")]
    DocumentRefused(String),
    /// A reference in the body points at nothing suitable.
    #[error("{path}: {message}")]
    Reference {
        /// Where in the body.
        path: String,
        /// What is wrong.
        message: String,
    },
    /// The parent cannot hold this type (spec 4.3).
    #[error("a `{parent}` cannot contain a `{child}`")]
    ParentRefused {
        /// The parent's type.
        parent: TypeRef,
        /// The child's type.
        child: TypeName,
    },
    /// The operation needs a live object, or a live parent.
    #[error("object {id} is {state:?}, not live")]
    NotLive {
        /// The object.
        id: ObjectId,
        /// Its state.
        state: State,
    },
    /// Another change got there first: something this change alters has changed since the
    /// version it was based on (spec 4.6, 5.7, decision 0010).
    #[error("object {id} has changed since the version this change was based on")]
    Conflict {
        /// The object.
        id: ObjectId,
        /// The object as it is now, if the actor can view it.
        current: Option<Box<Object>>,
    },
    /// An app action's id was already used by someone else (decision 0053).
    #[error("this action id has already been used")]
    ActionIdUsed,
    /// A client-chosen object id is not a `UUIDv7`, or is already used in the org.
    #[error("{0} cannot be used as a new object's id")]
    BadObjectId(ObjectId),
    /// A mutation that creates an object must carry the id the client chose (decision 0010).
    #[error("a created object's id must be chosen by the client")]
    MissingObjectId,
    /// A batch of mutations is too large or names a mutation twice (spec 5.7).
    #[error("{0}")]
    BadBatch(String),
    /// The device, or its user, may not sign in: not enrolled, not active, or revoked. Says no
    /// more, so that sign-in reveals nothing (spec 2.4).
    #[error("this device may not sign in")]
    DeviceRefused,
    /// Enrolment was refused: the code is unknown, used, withdrawn or expired, its user is
    /// disabled, or the key is already enrolled. Which one is not said (spec 5.3).
    #[error("enrolment refused")]
    EnrolmentRefused,
    /// No such device, or none the actor may see.
    #[error("no device {0}")]
    DeviceNotFound(scribant_model::DeviceId),
    /// No such request for emergency access (spec 4.11).
    #[error("no request {0}")]
    NoSuchRequest(uuid::Uuid),
    /// The request for emergency access no longer waits, or its access is over.
    #[error("request {0} is already decided or over")]
    RequestDecided(uuid::Uuid),
    /// A push token that is not Apple's lower-case hex, or an unknown push environment.
    #[error("not a push token: {0}")]
    BadPushToken(String),
    /// The org has no signing key.
    #[error("the org has no signing key")]
    NoSigningKey,
    /// A patch must be a JSON object of fields.
    #[error("a patch must be a JSON object of fields")]
    BadPatch,
    /// The tree would be deeper than allowed (spec 4.3).
    #[error("the tree would be {depth} levels below the org root; the limit is {limit}")]
    TooDeep {
        /// The resulting number of ancestors of the deepest object.
        depth: usize,
        /// The limit.
        limit: usize,
    },
    /// An object cannot move into itself or below itself.
    #[error("object {0} cannot move into itself or one of its descendants")]
    Cycle(ObjectId),
    /// The object or annotation belongs to an app, and only that app's actions write it
    /// (decision 0052).
    #[error("only the `{app}` app can change this {what}")]
    AppOwned {
        /// The app.
        app: scribant_model::Namespace,
        /// What was to be written: a type or annotation kind.
        what: String,
    },
    /// Only an inheriting container can cap what it inherits (decision 0052).
    #[error("only a container that inherits can cap what it inherits")]
    CappedWithoutInheriting,
    /// The org root is created with the org and never moved or trashed.
    #[error("the org root cannot be moved or trashed")]
    Root,
    /// Restore needs a trashed object.
    #[error("object {0} is not in the trash")]
    NotTrashed(ObjectId),
    /// Only the object that was trashed can be restored; the rest of its subtree comes with it.
    #[error("object {id} was trashed with {root}; restore {root} instead")]
    NotTrashRoot {
        /// The object asked for.
        id: ObjectId,
        /// The object whose trashing took it there.
        root: ObjectId,
    },
    /// Only containers may stop or cap inheritance (spec 4.2, decision 0052).
    #[error("only containers can stop or cap inheriting grants")]
    InheritsOnNonContainer,
    /// The type has no lifecycle, or does not allow this move.
    #[error("{0}")]
    Lifecycle(String),
    /// The acting user may not do this (spec 4.9, 4.11). Someone who cannot see an object gets
    /// [`StoreError::NotFound`] instead.
    #[error("not allowed: {action}{}", .object.map(|o| format!(" on {o}")).unwrap_or_default())]
    Forbidden {
        /// The verb or org action.
        action: String,
        /// The object, for verbs.
        object: Option<ObjectId>,
    },
    /// The permission context names no user of this org.
    #[error("no user {0} in this org")]
    UnknownActor(PrincipalId),
    /// No such user or group in this org.
    #[error("no principal {0} in this org")]
    UnknownPrincipal(PrincipalId),
    /// The principal is not a user, where only a user will do.
    #[error("{0} is not a user")]
    NotAUser(PrincipalId),
    /// The principal is not a group.
    #[error("{0} is not a group")]
    NotAGroup(PrincipalId),
    /// The principal is an external contact, which only receives mail: it holds no grant and
    /// is in no group (spec 4.8).
    #[error("{0} is an external contact, which holds no grant and joins no group")]
    ExternalContact(PrincipalId),
    /// Text that is not an email address Scribant accepts.
    #[error("{0}")]
    InvalidAddress(#[from] scribant_model::AddressError),
    /// More contacts asked for at once than [`crate::MAX_CONTACTS`].
    #[error("ask for at most {0} contacts at once")]
    TooManyContacts(usize),
    /// All Members holds every user of the org, kept so by the store; nobody changes who is in
    /// it (decision 0061).
    #[error("All Members holds everyone in the org; its members cannot be changed")]
    AllMembers,
    /// A mailbox's audience changes only with its mailbox, and is never a role mailbox's linked
    /// group (decision 0065).
    #[error("this group is a mailbox's; it changes only with its mailbox")]
    MailboxMembers,
    /// A mailbox is changed only through Mail's own functions, which keep its audience and
    /// fields in step: never edited, moved, trashed, restored or shared directly (decision
    /// 0066).
    #[error("a mailbox changes only through Mail")]
    Mailbox,
    /// Someone's My files is theirs: never moved, trashed, shared as a whole, given another
    /// owner or made to inherit (decision 0109). What is in it is shared one item at a time.
    #[error("My files is its owner's alone; share what is in it instead")]
    MyFiles,
    /// A space's templates go with the space: never moved or trashed on their own
    /// (decision 0111).
    #[error("a space's templates go with the space")]
    Templates,
    /// Someone else has the file checked out, so only they add its versions until it is
    /// checked in (spec 8.4, decision 0109).
    #[error("{by} has this file checked out")]
    CheckedOut {
        /// Who has it.
        by: PrincipalId,
    },
    /// A change to mail is not allowed, such as too many delegates (decision 0066).
    #[error("{0}")]
    MailRefused(String),
    /// The org has no mail domain of this name (spec 6.8).
    #[error("no mail domain {0} in this org")]
    NoSuchMailDomain(String),
    /// A mail domain belongs to one org on the instance, since mail coming in is routed by its
    /// domain (spec 6.8).
    #[error("the mail domain {0} is already in use")]
    MailDomainTaken(String),
    /// The org has no external address like this (spec 6.8).
    #[error("no address {0} in this org")]
    NoSuchMailAddress(String),
    /// The org's home space and #home channel stay as they are: they cannot be trashed, moved,
    /// closed or archived (decision 0061).
    #[error("the org's home space and #home channel cannot be trashed, moved, closed or archived")]
    Home,
    /// The object is an archived space, or in one: it can be read, and nothing in it changes
    /// until the space is brought back (spec 10.1).
    #[error("this space is archived: nothing in it can be changed until it is brought back")]
    Archived(ObjectId),
    /// A grant cannot be added or removed.
    #[error(transparent)]
    Grant(#[from] GrantRefusal),
    /// The same principal already holds the same role by a grant on this object.
    #[error("that grant already exists")]
    GrantExists,
    /// A body names a file its writer may not share, so it cannot be attached and its readers
    /// could not open it (spec 4.5, decision 0076).
    #[error("“{name}” cannot be attached: attaching a file takes `share` on it")]
    NotShareable {
        /// The file.
        file: ObjectId,
        /// Its name.
        name: String,
    },
    /// A grant from an attachment goes only with the attachment (spec 4.5, decision 0031).
    #[error("this access comes from an attachment on {0}; remove the attachment instead")]
    LinkGrant(ObjectId),
    /// An upload refused before it starts: too large, or a name or type a file may not hold.
    #[error("upload refused: {0}")]
    UploadRefused(String),
    /// No upload of the actor's has this id.
    #[error("no such upload: {0}")]
    NoSuchUpload(uuid::Uuid),
    /// An upload finished before every part arrived.
    #[error("the upload is missing {0} part(s)")]
    UploadIncomplete(usize),
    /// An upload whose content does not match its declared hash.
    #[error("the uploaded content does not match its declared SHA-256")]
    UploadMismatch,
    /// A ticket that is unknown, expired, or no longer usable.
    #[error("no such ticket")]
    NoSuchTicket,
    /// No notification with this id is the actor's, or its object is no longer theirs to view
    /// (decision 0033).
    #[error("no notification {0}")]
    NoSuchNotification(scribant_model::AnnotationId),
    /// A file version with no thumbnail.
    #[error("no thumbnail for {0}")]
    NoThumbnail(ObjectId),
    /// A file version with no preview (decision 0110).
    #[error("no preview for {0}")]
    NoPreview(ObjectId),
    /// An implicit grant from a field changes only with the field (spec 4.12, decision 0030).
    #[error("this access comes from the object's `{0}` field; change the field instead")]
    FieldGrant(FieldName),
    /// No such grant, or one the user cannot see.
    #[error("no grant {0}")]
    NoSuchGrant(GrantId),
    /// An expiry must be in the future.
    #[error("a grant's expiry must be in the future")]
    ExpiryPassed,
    /// A role was refused.
    #[error(transparent)]
    Role(#[from] RoleError),
    /// A role in use by grants cannot be removed.
    #[error("role `{0}` is still granted")]
    RoleInUse(RoleName),
    /// No such role.
    #[error("no role `{0}`")]
    UnknownRole(RoleName),
    /// Every org keeps at least one active Owner (spec 4.11).
    #[error("the org must keep at least one active Owner")]
    LastOwner,
    /// A group cannot contain itself, directly or through other groups.
    #[error("that membership would make a group contain itself")]
    GroupCycle,
    /// Groups nest at most this deep (spec 4.8).
    #[error("groups can nest at most {0} levels")]
    GroupTooDeep(usize),
    /// Already a member.
    #[error("already a member of that group")]
    AlreadyMember,
    /// Not a member.
    #[error("not a member of that group")]
    NotAMember,
    /// A name is empty or too long.
    #[error("{0}")]
    InvalidName(String),
    /// The audit schema is missing or older than this server needs (decision 0009).
    #[error("audit log not ready: {0}")]
    AuditNotInstalled(String),
    /// The server's role could read, change or own the audit log (decision 0009).
    #[error("refusing to run: {0}")]
    AuditExposed(String),
    /// Stored data does not match what the store wrote. A bug or tampering.
    #[error("stored data is inconsistent: {0}")]
    Corrupt(String),
    /// A backup or restore cannot go ahead, or `pg_dump` or `pg_restore` failed (decision
    /// 0039).
    #[error("{0}")]
    Backup(String),
}

/// Shorthand for store results.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;
