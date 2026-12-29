//! The interfaces of spec 7.3, as an app calls them. Each is a thin, typed view of the host.

use scribant_model::{
    Annotation, AnnotationId, EmailAddress, GrantId, Link, LinkType, Object, ObjectId, PrincipalId,
    Query, QueryPage, RoleName, TypeName,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::error::{Error, Result};
use std::collections::BTreeSet;

use crate::host::{Host, NewMessage, NewObject, Remind};
use crate::{
    Children, Contact, Grant, Group, Home, Linked, Mailbox, MailboxChange, Person, SettingKey,
};

macro_rules! interface {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy)]
        pub struct $name<'a> {
            host: &'a dyn Host,
        }

        impl<'a> $name<'a> {
            pub(crate) fn new(host: &'a dyn Host) -> Self {
                Self { host }
            }
        }

        impl std::fmt::Debug for $name<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($name))
            }
        }
    };
}

interface!(
    /// Objects (spec 7.3, `objects`). Reading needs the `read` scope on the object's type, and
    /// changing it `write`.
    Objects
);
interface!(
    /// Links between objects (spec 4.5, 7.3). Making one needs `write` on the source's type
    /// and `read` on the target's.
    Links
);
interface!(
    /// Grants (spec 4.10, 7.3). Listing needs `read` on the object's type, and granting or
    /// revoking `write`. The user's own rules on who may grant what apply as everywhere.
    Grants
);
interface!(
    /// People and groups, and external contacts (spec 4.8, 7.3). Needs the `directory = "read"`
    /// scope.
    Directory
);
interface!(
    /// Annotations (spec 8.1, decision 0028). Needs `read` on the object's type, and on the
    /// kind to read it or `write` to change it.
    Annotations
);
interface!(
    /// Notifications (spec 8.6, decision 0033). Needs the `notify = true` scope.
    Notifications
);
interface!(
    /// Messaging (spec 7.3, 8.1, decisions 0053 and 0066): posting messages and mail, with
    /// the notifications they cause, who is online, and mailboxes. Needs `write` on the
    /// message's type to post, `read` on the conversation's to see who is online, and `write`
    /// on `coldline.mail.mailbox` for mailboxes.
    Messaging
);
interface!(
    /// The app's own settings in the org (spec 7.3): at most 1 MiB, audited by key. Secret
    /// values are sealed at rest and never logged.
    Settings
);

impl Objects<'_> {
    /// One object.
    ///
    /// # Errors
    /// [`Error::NotFound`] if it does not exist or the user cannot view it;
    /// [`Error::OutOfScope`] if the app may not read its type.
    pub async fn get(&self, id: ObjectId) -> Result<Object> {
        self.host.get(id).await
    }

    /// A page of a container's children the user can view and the app may read, in id order:
    /// up to `limit`, after `after`.
    ///
    /// # Errors
    /// As [`Objects::get`], for the container.
    pub async fn children(
        &self,
        parent: ObjectId,
        include_trashed: bool,
        after: Option<ObjectId>,
        limit: u32,
    ) -> Result<Children> {
        self.host
            .children(parent, include_trashed, after, limit)
            .await
    }

    /// A page of one type's objects matching `query`, filtered by what the user can view
    /// (spec 7.3).
    ///
    /// # Errors
    /// [`Error::Refused`] if a filter names a field that is not indexed;
    /// [`Error::OutOfScope`] if the app may not read the type.
    pub async fn query(&self, query: Query) -> Result<QueryPage<Object>> {
        self.host.query(query).await
    }

    /// Creates an object.
    ///
    /// # Errors
    /// [`Error::Denied`] without `create_child` on the parent; [`Error::Invalid`] if the body
    /// does not fit the type; [`Error::OutOfScope`] if the app may not write the type.
    pub async fn create(&self, new: NewObject) -> Result<Object> {
        self.host.create(new).await
    }

    /// Changes the fields `patch` names, based on version `base`; a null removes a field.
    ///
    /// # Errors
    /// [`Error::Conflict`] if a field it changes has changed since `base`; otherwise as
    /// [`Objects::create`].
    pub async fn update(
        &self,
        id: ObjectId,
        base: u64,
        patch: Map<String, Value>,
    ) -> Result<Object> {
        self.host.update(id, base, patch).await
    }

    /// Moves an object to another container.
    ///
    /// # Errors
    /// As [`Objects::update`].
    pub async fn move_to(&self, id: ObjectId, base: u64, parent: ObjectId) -> Result<Object> {
        self.host.move_to(id, base, parent).await
    }

    /// Moves an object, and everything below it, to the trash.
    ///
    /// # Errors
    /// As [`Objects::update`].
    pub async fn trash(&self, id: ObjectId, base: u64) -> Result<Object> {
        self.host.trash(id, base).await
    }

    /// Brings an object back from the trash.
    ///
    /// # Errors
    /// As [`Objects::update`].
    pub async fn restore(&self, id: ObjectId, base: u64) -> Result<Object> {
        self.host.restore(id, base).await
    }

    /// Moves an object to another state of its lifecycle.
    ///
    /// # Errors
    /// [`Error::Refused`] if the lifecycle does not allow it; otherwise as
    /// [`Objects::update`].
    pub async fn transition(&self, id: ObjectId, base: u64, to: &str) -> Result<Object> {
        self.host.transition(id, base, to.to_owned()).await
    }

    /// The user's verbs on an object, by name: core verbs such as `edit`, and the type's own,
    /// such as `chat.mention_all` (spec 4.9).
    ///
    /// # Errors
    /// As [`Objects::get`].
    pub async fn verbs(&self, id: ObjectId) -> Result<BTreeSet<String>> {
        self.host.verbs(id).await
    }

    /// The org's Direct container, which holds direct conversations (spec 8.2, decision
    /// 0052). Every active member may view it.
    ///
    /// # Errors
    /// [`Error::OutOfScope`] if the app may not read `coldline.direct`.
    pub async fn direct_container(&self) -> Result<Object> {
        self.host.direct_container().await
    }
}

impl Links<'_> {
    /// Links `source` to `target`. Linking again changes nothing.
    ///
    /// # Errors
    /// [`Error::Denied`] without `edit` on the source; [`Error::NotFound`] if the user cannot
    /// view the target.
    pub async fn link(
        &self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> Result<Link> {
        self.host.link(source, target, link_type).await
    }

    /// Removes a link; returns whether there was one.
    ///
    /// # Errors
    /// As [`Links::link`].
    pub async fn unlink(
        &self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> Result<bool> {
        self.host.unlink(source, target, link_type).await
    }

    /// The links from `source`. A link to something the user cannot view, or the app may not
    /// read, has no target: an attachment or reply is shown as restricted, and other types are
    /// left out (spec 4.5).
    ///
    /// # Errors
    /// As [`Objects::get`], for `source`.
    pub async fn outgoing(&self, source: ObjectId) -> Result<Vec<Linked>> {
        self.host.outgoing(source).await
    }

    /// The links to `target` from objects the user can view and the app may read.
    ///
    /// # Errors
    /// As [`Objects::get`], for `target`.
    pub async fn backlinks(&self, target: ObjectId) -> Result<Vec<Linked>> {
        self.host.backlinks(target).await
    }
}

impl Grants<'_> {
    /// The grants made on an object itself.
    ///
    /// # Errors
    /// As [`Objects::get`].
    pub async fn list(&self, object: ObjectId) -> Result<Vec<Grant>> {
        self.host.grants(object).await
    }

    /// Grants `principal` a role on an object, lapsing at `expires_at` if given.
    ///
    /// # Errors
    /// [`Error::Denied`] if the user may not give this role here (spec 4.10).
    pub async fn grant(
        &self,
        object: ObjectId,
        principal: PrincipalId,
        role: &RoleName,
        expires_at: Option<OffsetDateTime>,
        reason: Option<&str>,
    ) -> Result<Grant> {
        self.host
            .grant(
                object,
                principal,
                role.clone(),
                expires_at,
                reason.map(str::to_owned),
            )
            .await
    }

    /// Revokes a grant made on `object`.
    ///
    /// # Errors
    /// [`Error::NotFound`] if there is no such grant on the object; [`Error::Denied`] if the
    /// user may not revoke it.
    pub async fn revoke(&self, object: ObjectId, grant: GrantId) -> Result<()> {
        self.host.revoke(object, grant).await
    }
}

impl Directory<'_> {
    /// Everyone in the org, by name.
    ///
    /// # Errors
    /// [`Error::OutOfScope`] without the `directory` scope.
    pub async fn people(&self) -> Result<Vec<Person>> {
        self.host.people().await
    }

    /// Every group in the org, by name.
    ///
    /// # Errors
    /// As [`Directory::people`].
    pub async fn groups(&self) -> Result<Vec<Group>> {
        self.host.groups().await
    }

    /// The org's home space and #home channel, once made (decision 0061).
    ///
    /// # Errors
    /// As [`Directory::people`].
    pub async fn home(&self) -> Result<Option<Home>> {
        self.host.home().await
    }

    /// A group's direct members, people and groups.
    ///
    /// # Errors
    /// [`Error::NotFound`] if it is not a group; otherwise as [`Directory::people`].
    pub async fn members(&self, group: PrincipalId) -> Result<Vec<PrincipalId>> {
        self.host.group_members(group).await
    }

    /// Whether `principal` belongs to `group`, directly or through nested groups.
    ///
    /// # Errors
    /// As [`Directory::members`].
    pub async fn is_member(&self, principal: PrincipalId, group: PrincipalId) -> Result<bool> {
        self.host.is_member(principal, group).await
    }

    /// The external contact with `address`, made if it is new, to address mail to someone
    /// outside the org (spec 4.8). One address is one contact; a new one takes `name` as its
    /// display name, and an existing one keeps its own.
    ///
    /// # Errors
    /// [`Error::Refused`] if `name` is empty or too long; otherwise as [`Directory::people`].
    pub async fn contact(&self, address: &EmailAddress, name: Option<&str>) -> Result<Contact> {
        self.host
            .find_contact(address.clone(), name.map(str::to_owned))
            .await
    }

    /// Of the contacts `ids` names, those the user may read, in id order: each they found by
    /// its address, or see named on an object they can view. Any other id is left out.
    ///
    /// # Errors
    /// [`Error::Refused`] if more than 1,500 are asked for; otherwise as
    /// [`Directory::people`].
    pub async fn contacts(&self, ids: &[PrincipalId]) -> Result<Vec<Contact>> {
        self.host.contacts(ids.to_vec()).await
    }
}

impl Annotations<'_> {
    /// Sets the user's annotation of `kind` on an object, or the object's for a kind with one
    /// per object.
    ///
    /// # Errors
    /// [`Error::Denied`] without the kind's verb; [`Error::Invalid`] if the value does not fit
    /// the kind.
    pub async fn set(
        &self,
        object: ObjectId,
        kind: &TypeName,
        key: &str,
        value: Value,
    ) -> Result<Annotation> {
        self.host
            .annotate(object, kind.clone(), key.to_owned(), value)
            .await
    }

    /// Clears the user's annotation, the object's, or with `holder` someone else's shared one
    /// (which needs `manage`). Returns the annotation cleared, if there was one.
    ///
    /// # Errors
    /// As [`Annotations::set`].
    pub async fn clear(
        &self,
        object: ObjectId,
        kind: &TypeName,
        key: &str,
        holder: Option<PrincipalId>,
    ) -> Result<Option<AnnotationId>> {
        self.host
            .clear_annotation(object, kind.clone(), key.to_owned(), holder)
            .await
    }

    /// The annotations on an object the user may see, of kinds the app may read.
    ///
    /// # Errors
    /// As [`Objects::get`].
    pub async fn on(&self, object: ObjectId) -> Result<Vec<Annotation>> {
        self.host.annotations(object).await
    }
}

impl Notifications<'_> {
    /// Notifies people and groups about an object, as the app (spec 8.6). Each person is
    /// notified only if they can view the object, are active, and have not silenced the
    /// container; group members are notified one by one, and the user calling is never
    /// notified. Nothing says who was skipped.
    ///
    /// # Errors
    /// [`Error::OutOfScope`] without the `notify` scope, or `read` on the object's type;
    /// [`Error::NotFound`] if the user cannot view the object; [`Error::Refused`] for no
    /// recipients or more than 100, an empty title or one over 200 characters, or text over
    /// 1000.
    pub async fn send(
        &self,
        object: ObjectId,
        recipients: &[PrincipalId],
        title: &str,
        text: Option<&str>,
    ) -> Result<()> {
        self.host
            .notify(
                object,
                recipients.to_vec(),
                title.to_owned(),
                text.map(str::to_owned),
            )
            .await
    }
}

impl Notifications<'_> {
    /// Tells the user the app acts for about `object`, as they asked: a reminder they set,
    /// or something they scheduled that could not be done (decision 0056). It reaches them
    /// however quiet they made the place, while they can view the object; if they no longer
    /// can, nothing is said. Their device puts it in words.
    ///
    /// # Errors
    /// [`Error::OutOfScope`] without the `notify` scope, or `read` on the object's type.
    pub async fn remind(&self, object: ObjectId, remind: Remind) -> Result<()> {
        self.host.remind(object, remind).await
    }
}

impl Messaging<'_> {
    /// Posts a message, and notifies its audiences, in one step: the people and groups its
    /// body mentions first, then each audience in order, each person once. Posting a message
    /// the user already posted, with the same id, in the same place, returns it and notifies
    /// nobody again.
    ///
    /// # Errors
    /// As [`Objects::create`]; [`Error::Refused`] if an audience names more than 1,000.
    pub async fn post(&self, message: NewMessage) -> Result<Object> {
        self.host.post(message).await
    }

    /// The people online now who can view `conversation`, for `@here` (decision 0032).
    ///
    /// # Errors
    /// As [`Objects::get`], for the conversation.
    pub async fn online(&self, conversation: ObjectId) -> Result<Vec<PrincipalId>> {
        self.host.online(conversation).await
    }

    /// The org's Mail container, made now if it has none (decision 0065). Mail is posted in
    /// it.
    ///
    /// # Errors
    /// [`Error::OutOfScope`] without `read` on `coldline.mail`.
    pub async fn mail_container(&self) -> Result<Object> {
        self.host.mail_container().await
    }

    /// `user`'s personal mailbox, made now if they have none (decision 0065).
    ///
    /// # Errors
    /// [`Error::OutOfScope`] without `write` on `coldline.mail.mailbox`; [`Error::Refused`]
    /// if `user` is not an active user and has no mailbox.
    pub async fn mailbox(&self, user: PrincipalId) -> Result<Mailbox> {
        self.host.mailbox(user).await
    }

    /// Every mailbox in the org, as the directory lists them (decision 0066).
    ///
    /// # Errors
    /// [`Error::OutOfScope`] without `read` on `coldline.mail.mailbox` and the directory.
    pub async fn mailboxes(&self) -> Result<Vec<Mailbox>> {
        self.host.mailboxes().await
    }

    /// The mailbox with the external address `address`, if it is on one of the org's mail
    /// domains and a mailbox has it (spec 8.3): mail to it stays inside.
    ///
    /// # Errors
    /// As [`Messaging::mailboxes`].
    pub async fn mailbox_at(&self, address: &EmailAddress) -> Result<Option<Mailbox>> {
        self.host.mailbox_at(address.clone()).await
    }

    /// The address mail from `mailbox` goes out from, if it has one on a verified domain
    /// (decision 0099). Mail to outside addresses goes only from a mailbox that has one.
    ///
    /// # Errors
    /// As [`Messaging::mailboxes`].
    pub async fn outside_address(&self, mailbox: ObjectId) -> Result<Option<EmailAddress>> {
        self.host.outside_address(mailbox).await
    }

    /// Makes a role mailbox at `address`, linked to `group` (decision 0065). For an Owner or
    /// Admin.
    ///
    /// # Errors
    /// [`Error::Denied`] for anyone else; [`Error::Refused`] if the address is taken or not
    /// valid, or `group` cannot be linked.
    pub async fn create_mailbox(
        &self,
        address: &str,
        name: &str,
        group: PrincipalId,
    ) -> Result<Mailbox> {
        self.host
            .create_mailbox(address.to_owned(), name.to_owned(), group)
            .await
    }

    /// Changes a role mailbox's address, name or linked group (decision 0066). For an Owner
    /// or Admin.
    ///
    /// # Errors
    /// As [`Messaging::create_mailbox`]; [`Error::NotFound`] if it is not a role mailbox.
    pub async fn update_mailbox(&self, mailbox: ObjectId, change: MailboxChange) -> Result<Object> {
        self.host.update_mailbox(mailbox, change).await
    }

    /// Sets the delegates on a personal mailbox: by its user, or by a delegate taking only
    /// themselves off (decision 0066). Returns the delegates now.
    ///
    /// # Errors
    /// [`Error::Denied`] for anyone else; [`Error::Refused`] for someone who is not an active
    /// person, the user themselves, or more than [`crate::MAX_DELEGATES`].
    pub async fn set_delegates(
        &self,
        mailbox: ObjectId,
        delegates: &[PrincipalId],
    ) -> Result<Vec<PrincipalId>> {
        self.host.set_delegates(mailbox, delegates.to_vec()).await
    }

    /// Records, for its sender, that the user opened a mail item (decision 0066). Returns
    /// whether this was the first time.
    ///
    /// # Errors
    /// As [`Objects::get`]; [`Error::OutOfScope`] without `write` on `coldline.mail.item`.
    pub async fn receipt(&self, item: ObjectId) -> Result<bool> {
        self.host.receipt(item).await
    }
}

impl Settings<'_> {
    /// A setting, read as `T`, if it is set.
    ///
    /// # Errors
    /// [`Error::Refused`] if the stored value is not a `T`.
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.host
            .setting(key.to_owned())
            .await?
            .map(|v| {
                serde_json::from_value(v).map_err(|e| {
                    Error::Refused(format!("setting `{key}` is not of this type: {e}"))
                })
            })
            .transpose()
    }

    /// Sets a setting.
    ///
    /// # Errors
    /// [`Error::Refused`] for a bad key, or if the app's settings would pass 1 MiB.
    pub async fn set<T: Serialize + Sync>(&self, key: &str, value: &T) -> Result<()> {
        let value = serde_json::to_value(value)
            .map_err(|e| Error::Refused(format!("setting `{key}` cannot be stored: {e}")))?;
        self.host.set_setting(key.to_owned(), value, false).await
    }

    /// Sets a secret: sealed at rest with the instance master key, and never logged.
    ///
    /// # Errors
    /// As [`Settings::set`].
    pub async fn set_secret(&self, key: &str, value: &str) -> Result<()> {
        self.host
            .set_setting(key.to_owned(), Value::String(value.to_owned()), true)
            .await
    }

    /// Removes a setting; returns whether it was set.
    ///
    /// # Errors
    /// If the server fails.
    pub async fn delete(&self, key: &str) -> Result<bool> {
        self.host.delete_setting(key.to_owned()).await
    }

    /// The keys set, in order, each with whether it is secret.
    ///
    /// # Errors
    /// If the server fails.
    pub async fn keys(&self) -> Result<Vec<SettingKey>> {
        self.host.setting_keys().await
    }
}
