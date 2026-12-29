//! One call's SDK host: bound to a user, an org and an app (spec 7.3, 7.4, decision 0029).
//!
//! Every method checks the app's scopes for the types and kinds it touches, then goes to the
//! store with the user's permission context, which checks the user's permissions. A call is
//! allowed only if both allow it. Scope checks need the object's type, so each first reads the
//! object as the user; one the user cannot view is [`Error::NotFound`] before any scope is
//! looked at, so scopes never reveal what the user could not see.

use std::sync::Arc;

use scribant_model::{
    Annotation, AnnotationId, EmailAddress, GrantId, Link, LinkType, Object, ObjectId,
    PluginManifest, PrincipalId, Query, QueryPage, RoleName, ScopeAccess, TypeName,
};
use std::collections::BTreeSet;

use scribant_sdk::{
    BoxFuture, Children, Contact, Context, Error, Grant, Group, Home, Host, Linked, Mailbox,
    MailboxChange, NewMessage, NewObject, Person, Reason, Remind, Result, SettingKey,
};
use scribant_store::{Audience, PermissionContext, Store, StoredSetting};
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::errors::from_store;
use crate::{Presence, Sealer};

/// Binds a sealed setting to its org, app and key, so a sealed value cannot be moved to
/// another app's settings or another key and still open.
const SEAL_PURPOSE: &[u8] = b"coldline plugin setting v1";

pub(crate) struct Session {
    store: Store,
    sealer: Arc<dyn Sealer>,
    presence: Arc<dyn Presence>,
    ctx: PermissionContext,
    context: Context,
    manifest: Arc<PluginManifest>,
}

const fn access_word(access: ScopeAccess) -> &'static str {
    match access {
        ScopeAccess::Read => "read",
        ScopeAccess::Write => "write",
    }
}

fn grant_of(g: scribant_store::Grant) -> Grant {
    Grant {
        id: g.id,
        object: g.object,
        principal: g.principal,
        role: g.role,
        granted_by: g.granted_by,
        granted_at: g.granted_at,
        expires_at: g.expires_at,
        reason: g.reason,
        field: g.field,
    }
}

fn contact_of(c: scribant_store::Contact) -> Contact {
    Contact {
        id: c.id,
        address: c.address,
        name: c.name,
    }
}

impl Session {
    pub(crate) fn new(
        store: Store,
        sealer: Arc<dyn Sealer>,
        presence: Arc<dyn Presence>,
        ctx: PermissionContext,
        context: Context,
        manifest: Arc<PluginManifest>,
    ) -> Self {
        Self {
            store,
            sealer,
            presence,
            ctx,
            context,
            manifest,
        }
    }

    fn allows(&self, name: &TypeName, access: ScopeAccess) -> bool {
        self.manifest.scopes.allows(name, access)
    }

    fn scope(&self, name: &TypeName, access: ScopeAccess) -> Result<()> {
        if self.allows(name, access) {
            Ok(())
        } else {
            Err(Error::OutOfScope(format!(
                "{} on `{name}`",
                access_word(access)
            )))
        }
    }

    /// Making and changing mailboxes needs `write` on the mailbox type (decision 0066).
    fn mailbox_scope(&self) -> Result<()> {
        self.scope(&scribant_model::builtin::mail_mailbox(), ScopeAccess::Write)
    }

    fn directory_scope(&self) -> Result<()> {
        if self.manifest.scopes.directory {
            Ok(())
        } else {
            Err(Error::OutOfScope("directory".into()))
        }
    }

    /// The object as the user sees it, if the app may do `access` on its type.
    async fn object(&self, id: ObjectId, access: ScopeAccess) -> Result<Object> {
        let object = self.store.get(&self.ctx, id).await.map_err(from_store)?;
        self.scope(&object.type_ref.name, access)?;
        Ok(object)
    }

    fn purpose(&self, key: &str) -> Vec<u8> {
        let mut purpose = SEAL_PURPOSE.to_vec();
        for part in [self.context.app.as_str(), key] {
            purpose.push(0);
            purpose.extend_from_slice(part.as_bytes());
        }
        purpose
    }

    fn open(&self, key: &str, sealed: &[u8]) -> Result<Value> {
        let plain = self
            .sealer
            .open(self.context.org, &self.purpose(key), sealed)
            .map_err(|_| {
                tracing::error!(app = %self.context.app, key, "a secret setting would not open");
                Error::Failed
            })?;
        String::from_utf8(plain).map(Value::String).map_err(|_| {
            tracing::error!(app = %self.context.app, key, "a secret setting is not text");
            Error::Failed
        })
    }

    fn seal(&self, key: &str, value: &Value) -> Result<Vec<u8>> {
        let Value::String(text) = value else {
            return Err(Error::Refused("a secret setting is text".into()));
        };
        self.sealer
            .seal(self.context.org, &self.purpose(key), text.as_bytes())
            .map_err(|_| {
                tracing::error!(app = %self.context.app, key, "a secret setting would not seal");
                Error::Failed
            })
    }

    /// Hides the far end of a link the app may not read, as the store hides one the user may
    /// not view: restricted for attachments and replies, left out otherwise (spec 4.5).
    fn in_scope_target(&self, (mut link, object): Linked) -> Option<Linked> {
        match object {
            Some(o) if self.allows(&o.type_ref.name, ScopeAccess::Read) => Some((link, Some(o))),
            _ if link.link_type.shows_restricted() => {
                link.target = None;
                Some((link, None))
            }
            _ => None,
        }
    }
}

impl Host for Session {
    fn context(&self) -> &Context {
        &self.context
    }

    fn get(&self, id: ObjectId) -> BoxFuture<'_, Result<Object>> {
        Box::pin(self.object(id, ScopeAccess::Read))
    }

    fn children(
        &self,
        parent: ObjectId,
        include_trashed: bool,
        after: Option<ObjectId>,
        limit: u32,
    ) -> BoxFuture<'_, Result<Children>> {
        Box::pin(async move {
            self.object(parent, ScopeAccess::Read).await?;
            let (items, more) = self
                .store
                .children_page(&self.ctx, parent, include_trashed, after, Some(limit))
                .await
                .map_err(from_store)?;
            let items = items
                .into_iter()
                .filter(|o| self.allows(&o.type_ref.name, ScopeAccess::Read))
                .collect();
            Ok(Children { items, more })
        })
    }

    fn query(&self, query: Query) -> BoxFuture<'_, Result<QueryPage<Object>>> {
        Box::pin(async move {
            self.scope(&query.type_name, ScopeAccess::Read)?;
            self.store
                .query(&self.ctx, &query)
                .await
                .map_err(from_store)
        })
    }

    fn create(&self, new: NewObject) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.scope(&new.type_name, ScopeAccess::Write)?;
            self.object(new.parent, ScopeAccess::Read).await?;
            let mut stored = scribant_store::NewObject::new(new.type_name, new.parent, new.body);
            stored.id = new.id;
            stored.owner = new.owner;
            stored.inherits = new.inherits;
            stored.inherits_capped = new.inherits_capped;
            stored.classification = new.classification;
            stored.retention_class = new.retention_class;
            self.store
                .create(&self.ctx, stored)
                .await
                .map_err(from_store)
        })
    }

    fn update(
        &self,
        id: ObjectId,
        base: u64,
        patch: Map<String, Value>,
    ) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.object(id, ScopeAccess::Write).await?;
            self.store
                .update(&self.ctx, id, base, Value::Object(patch))
                .await
                .map_err(from_store)
        })
    }

    fn move_to(&self, id: ObjectId, base: u64, parent: ObjectId) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.object(id, ScopeAccess::Write).await?;
            self.object(parent, ScopeAccess::Read).await?;
            self.store
                .move_object(&self.ctx, id, base, parent)
                .await
                .map_err(from_store)
        })
    }

    fn trash(&self, id: ObjectId, base: u64) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.object(id, ScopeAccess::Write).await?;
            self.store
                .trash(&self.ctx, id, base)
                .await
                .map_err(from_store)
        })
    }

    fn restore(&self, id: ObjectId, base: u64) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.object(id, ScopeAccess::Write).await?;
            self.store
                .restore(&self.ctx, id, base)
                .await
                .map_err(from_store)
        })
    }

    fn transition(&self, id: ObjectId, base: u64, to: String) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.object(id, ScopeAccess::Write).await?;
            self.store
                .transition(&self.ctx, id, base, &to)
                .await
                .map_err(from_store)
        })
    }

    fn verbs(&self, id: ObjectId) -> BoxFuture<'_, Result<BTreeSet<String>>> {
        Box::pin(async move {
            self.object(id, ScopeAccess::Read).await?;
            self.store.verbs_on(&self.ctx, id).await.map_err(from_store)
        })
    }

    fn direct_container(&self) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.scope(
                &scribant_model::builtin::direct_container(),
                ScopeAccess::Read,
            )?;
            self.store
                .direct_container(&self.ctx)
                .await
                .map_err(from_store)
        })
    }

    fn link(
        &self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> BoxFuture<'_, Result<Link>> {
        Box::pin(async move {
            self.object(source, ScopeAccess::Write).await?;
            self.object(target, ScopeAccess::Read).await?;
            self.store
                .link(&self.ctx, source, target, link_type)
                .await
                .map_err(from_store)
        })
    }

    fn unlink(
        &self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            self.object(source, ScopeAccess::Write).await?;
            self.object(target, ScopeAccess::Read).await?;
            self.store
                .unlink(&self.ctx, source, target, link_type)
                .await
                .map_err(from_store)
        })
    }

    fn outgoing(&self, source: ObjectId) -> BoxFuture<'_, Result<Vec<Linked>>> {
        Box::pin(async move {
            self.object(source, ScopeAccess::Read).await?;
            let links = self
                .store
                .links_from(&self.ctx, source)
                .await
                .map_err(from_store)?;
            Ok(links
                .into_iter()
                .filter_map(|l| self.in_scope_target(l))
                .collect())
        })
    }

    fn backlinks(&self, target: ObjectId) -> BoxFuture<'_, Result<Vec<Linked>>> {
        Box::pin(async move {
            self.object(target, ScopeAccess::Read).await?;
            let links = self
                .store
                .links_to(&self.ctx, target)
                .await
                .map_err(from_store)?;
            Ok(links
                .into_iter()
                .filter(|(_, source)| {
                    source
                        .as_ref()
                        .is_some_and(|o| self.allows(&o.type_ref.name, ScopeAccess::Read))
                })
                .collect())
        })
    }

    fn grants(&self, object: ObjectId) -> BoxFuture<'_, Result<Vec<Grant>>> {
        Box::pin(async move {
            self.object(object, ScopeAccess::Read).await?;
            let grants = self
                .store
                .grants_on(&self.ctx, object)
                .await
                .map_err(from_store)?;
            Ok(grants.into_iter().map(grant_of).collect())
        })
    }

    fn grant(
        &self,
        object: ObjectId,
        principal: PrincipalId,
        role: RoleName,
        expires_at: Option<OffsetDateTime>,
        reason: Option<String>,
    ) -> BoxFuture<'_, Result<Grant>> {
        Box::pin(async move {
            self.object(object, ScopeAccess::Write).await?;
            self.store
                .grant(
                    &self.ctx,
                    object,
                    principal,
                    &role,
                    expires_at,
                    reason.as_deref(),
                )
                .await
                .map(grant_of)
                .map_err(from_store)
        })
    }

    fn revoke(&self, object: ObjectId, grant: GrantId) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            self.object(object, ScopeAccess::Write).await?;
            // The scope was checked on `object`, so the grant must be one made there.
            let on_object = self
                .store
                .grants_on(&self.ctx, object)
                .await
                .map_err(from_store)?
                .iter()
                .any(|g| g.id == grant);
            if !on_object {
                return Err(Error::NotFound);
            }
            self.store
                .revoke(&self.ctx, grant)
                .await
                .map_err(from_store)
        })
    }

    fn people(&self) -> BoxFuture<'_, Result<Vec<Person>>> {
        Box::pin(async move {
            self.directory_scope()?;
            let (people, _) = self
                .store
                .people_and_groups(&self.ctx)
                .await
                .map_err(from_store)?;
            Ok(people
                .into_iter()
                .map(|p| Person {
                    id: p.id,
                    name: p.name,
                    active: p.active,
                })
                .collect())
        })
    }

    fn groups(&self) -> BoxFuture<'_, Result<Vec<Group>>> {
        Box::pin(async move {
            self.directory_scope()?;
            let (_, groups) = self
                .store
                .people_and_groups(&self.ctx)
                .await
                .map_err(from_store)?;
            // A mailbox's audience is an address, not a group (decision 0065).
            Ok(groups
                .into_iter()
                .filter(|g| g.mailbox.is_none())
                .map(|g| Group {
                    id: g.id,
                    name: g.name,
                    everyone: g.everyone,
                })
                .collect())
        })
    }

    fn home(&self) -> BoxFuture<'_, Result<Option<Home>>> {
        Box::pin(async move {
            self.directory_scope()?;
            let home = self.store.home(&self.ctx).await.map_err(from_store)?;
            Ok(home.map(|h| Home {
                space: h.space,
                channel: h.channel,
            }))
        })
    }

    fn group_members(&self, group: PrincipalId) -> BoxFuture<'_, Result<Vec<PrincipalId>>> {
        Box::pin(async move {
            self.directory_scope()?;
            self.store
                .group_members(&self.ctx, group)
                .await
                .map_err(not_a_group)
        })
    }

    fn is_member(&self, principal: PrincipalId, group: PrincipalId) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            self.directory_scope()?;
            self.store
                .is_member(&self.ctx, principal, group)
                .await
                .map_err(not_a_group)
        })
    }

    fn find_contact(
        &self,
        address: EmailAddress,
        name: Option<String>,
    ) -> BoxFuture<'_, Result<Contact>> {
        Box::pin(async move {
            self.directory_scope()?;
            self.store
                .find_contact(&self.ctx, &address, name.as_deref())
                .await
                .map(contact_of)
                .map_err(from_store)
        })
    }

    fn contacts(&self, ids: Vec<PrincipalId>) -> BoxFuture<'_, Result<Vec<Contact>>> {
        Box::pin(async move {
            self.directory_scope()?;
            Ok(self
                .store
                .contacts(&self.ctx, &ids)
                .await
                .map_err(from_store)?
                .into_iter()
                .map(contact_of)
                .collect())
        })
    }

    fn annotate(
        &self,
        object: ObjectId,
        kind: TypeName,
        key: String,
        value: Value,
    ) -> BoxFuture<'_, Result<Annotation>> {
        Box::pin(async move {
            self.object(object, ScopeAccess::Read).await?;
            self.scope(&kind, ScopeAccess::Write)?;
            self.store
                .annotate(&self.ctx, object, &kind, &key, &value)
                .await
                .map_err(from_store)
        })
    }

    fn clear_annotation(
        &self,
        object: ObjectId,
        kind: TypeName,
        key: String,
        holder: Option<PrincipalId>,
    ) -> BoxFuture<'_, Result<Option<AnnotationId>>> {
        Box::pin(async move {
            self.object(object, ScopeAccess::Read).await?;
            self.scope(&kind, ScopeAccess::Write)?;
            self.store
                .clear_annotation(&self.ctx, object, &kind, &key, holder)
                .await
                .map_err(from_store)
        })
    }

    fn annotations(&self, object: ObjectId) -> BoxFuture<'_, Result<Vec<Annotation>>> {
        Box::pin(async move {
            self.object(object, ScopeAccess::Read).await?;
            let found = self
                .store
                .annotations(&self.ctx, object)
                .await
                .map_err(from_store)?;
            Ok(found
                .into_iter()
                .filter(|a| self.allows(&a.kind, ScopeAccess::Read))
                .collect())
        })
    }

    fn setting(&self, key: String) -> BoxFuture<'_, Result<Option<Value>>> {
        Box::pin(async move {
            let stored = self
                .store
                .setting(&self.ctx, &self.context.app, &key)
                .await
                .map_err(from_store)?;
            stored
                .map(|s| match s {
                    StoredSetting::Plain(v) => Ok(v),
                    StoredSetting::Sealed(sealed) => self.open(&key, &sealed),
                })
                .transpose()
        })
    }

    fn set_setting(&self, key: String, value: Value, secret: bool) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let stored = if secret {
                StoredSetting::Sealed(self.seal(&key, &value)?)
            } else {
                StoredSetting::Plain(value)
            };
            self.store
                .set_setting(&self.ctx, &self.context.app, &key, &stored)
                .await
                .map_err(from_store)
        })
    }

    fn delete_setting(&self, key: String) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            self.store
                .delete_setting(&self.ctx, &self.context.app, &key)
                .await
                .map_err(from_store)
        })
    }

    fn setting_keys(&self) -> BoxFuture<'_, Result<Vec<SettingKey>>> {
        Box::pin(async move {
            let keys = self
                .store
                .setting_keys(&self.ctx, &self.context.app)
                .await
                .map_err(from_store)?;
            Ok(keys
                .into_iter()
                .map(|(key, secret)| SettingKey { key, secret })
                .collect())
        })
    }

    fn notify(
        &self,
        object: ObjectId,
        recipients: Vec<PrincipalId>,
        title: String,
        text: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if !self.manifest.scopes.notify {
                return Err(Error::OutOfScope("notify".into()));
            }
            // Notifying about an object tells people about it, so the app must be able to read it.
            self.object(object, ScopeAccess::Read).await?;
            self.store
                .notify_for_app(
                    &self.ctx,
                    &self.context.app,
                    object,
                    &recipients,
                    &title,
                    text.as_deref(),
                )
                .await
                .map_err(from_store)
        })
    }

    fn remind(&self, object: ObjectId, remind: Remind) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if !self.manifest.scopes.notify {
                return Err(Error::OutOfScope("notify".into()));
            }
            // Something the user can no longer see, or that is gone, is not spoken of.
            match self.object(object, ScopeAccess::Read).await {
                Ok(_) => {}
                Err(Error::NotFound) => return Ok(()),
                Err(error) => return Err(error),
            }
            let remind = match remind {
                Remind::Reminder => scribant_store::Remind::Reminder,
                Remind::NotSent => scribant_store::Remind::NotSent,
            };
            self.store
                .remind(&self.ctx, object, remind)
                .await
                .map_err(from_store)
        })
    }

    fn post(&self, message: NewMessage) -> BoxFuture<'_, Result<Object>> {
        Box::pin(self.post_message(message))
    }

    fn online(&self, conversation: ObjectId) -> BoxFuture<'_, Result<Vec<PrincipalId>>> {
        Box::pin(self.online_in(conversation))
    }

    fn mail_container(&self) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.scope(
                &scribant_model::builtin::mail_container(),
                ScopeAccess::Read,
            )?;
            self.store
                .mail_container(&self.ctx)
                .await
                .map_err(from_store)
        })
    }

    fn mailbox(&self, user: PrincipalId) -> BoxFuture<'_, Result<Mailbox>> {
        Box::pin(async move {
            self.mailbox_scope()?;
            let made = self
                .store
                .personal_mailbox(&self.ctx, user)
                .await
                .map_err(from_store)?;
            Ok(Mailbox {
                id: made.id,
                audience: made.audience,
                user: Some(user),
                group: None,
                address: None,
                name: None,
            })
        })
    }

    fn mailboxes(&self) -> BoxFuture<'_, Result<Vec<Mailbox>>> {
        Box::pin(async move {
            self.scope(&scribant_model::builtin::mail_mailbox(), ScopeAccess::Read)?;
            self.directory_scope()?;
            let (_, groups) = self
                .store
                .people_and_groups(&self.ctx)
                .await
                .map_err(from_store)?;
            Ok(groups
                .into_iter()
                .filter_map(|g| {
                    let m = g.mailbox?;
                    Some(Mailbox {
                        id: m.id,
                        audience: g.id,
                        user: m.user,
                        group: m.group,
                        address: m.address,
                        name: m.name,
                    })
                })
                .collect())
        })
    }

    fn mailbox_at(&self, address: EmailAddress) -> BoxFuture<'_, Result<Option<Mailbox>>> {
        Box::pin(async move {
            let Some(found) = self
                .store
                .mailbox_with_address(&self.ctx, &address)
                .await
                .map_err(from_store)?
            else {
                return Ok(None);
            };
            Ok(self
                .mailboxes()
                .await?
                .into_iter()
                .find(|m| m.audience == found.audience))
        })
    }

    fn outside_address(&self, mailbox: ObjectId) -> BoxFuture<'_, Result<Option<EmailAddress>>> {
        Box::pin(async move {
            self.store
                .outside_address(&self.ctx, mailbox)
                .await
                .map_err(from_store)
        })
    }

    fn create_mailbox(
        &self,
        address: String,
        name: String,
        group: PrincipalId,
    ) -> BoxFuture<'_, Result<Mailbox>> {
        Box::pin(async move {
            self.mailbox_scope()?;
            let made = self
                .store
                .create_role_mailbox(&self.ctx, &address, &name, group)
                .await
                .map_err(from_store)?;
            Ok(Mailbox {
                id: made.id,
                audience: made.audience,
                user: None,
                group: Some(group),
                address: Some(address),
                name: Some(name),
            })
        })
    }

    fn update_mailbox(
        &self,
        mailbox: ObjectId,
        change: MailboxChange,
    ) -> BoxFuture<'_, Result<Object>> {
        Box::pin(async move {
            self.mailbox_scope()?;
            let change = scribant_store::RoleMailboxChange {
                address: change.address,
                name: change.name,
                group: change.group,
                support: change.support,
                ticket_key: change.ticket_key,
            };
            self.store
                .update_role_mailbox(&self.ctx, mailbox, &change)
                .await
                .map_err(from_store)
        })
    }

    fn set_delegates(
        &self,
        mailbox: ObjectId,
        delegates: Vec<PrincipalId>,
    ) -> BoxFuture<'_, Result<Vec<PrincipalId>>> {
        Box::pin(async move {
            self.mailbox_scope()?;
            self.store
                .set_delegates(&self.ctx, mailbox, &delegates)
                .await
                .map_err(from_store)
        })
    }

    fn receipt(&self, item: ObjectId) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            self.object(item, ScopeAccess::Write).await?;
            self.store
                .mail_receipt(&self.ctx, item)
                .await
                .map_err(from_store)
        })
    }
}

impl Session {
    async fn post_message(&self, message: NewMessage) -> Result<Object> {
        self.scope(&message.type_name, ScopeAccess::Write)?;
        self.object(message.parent, ScopeAccess::Read).await?;
        let mut stored =
            scribant_store::NewObject::new(message.type_name, message.parent, message.body);
        stored.id = Some(message.id);
        let audiences: Vec<Audience> = message
            .audiences
            .into_iter()
            .map(|a| Audience {
                reason: match a.reason {
                    Reason::Mention => scribant_store::Reason::Mention,
                    Reason::Message => scribant_store::Reason::Message,
                    Reason::Reply => scribant_store::Reason::Reply,
                    Reason::Activity => scribant_store::Reason::Activity,
                    Reason::Mail => scribant_store::Reason::Mail,
                },
                principals: a.principals,
            })
            .collect();
        self.store
            .post_message(&self.ctx, stored, &audiences, message.deliver)
            .await
            .map_err(from_store)
    }

    async fn online_in(&self, conversation: ObjectId) -> Result<Vec<PrincipalId>> {
        self.object(conversation, ScopeAccess::Read).await?;
        self.presence
            .online_in(self.ctx.clone(), conversation)
            .await
            .map_err(|_| {
                tracing::error!(app = %self.context.app, "presence could not answer");
                Error::Failed
            })
    }
}

/// A principal that is not a group of the org, as the SDK reports it.
fn not_a_group(error: scribant_store::StoreError) -> Error {
    match error {
        scribant_store::StoreError::UnknownPrincipal(_) => Error::NotFound,
        other => from_store(other),
    }
}
