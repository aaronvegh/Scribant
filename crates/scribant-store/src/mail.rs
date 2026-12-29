//! Mail's container and mailboxes (spec 8.3, decision 0065).
//!
//! A mailbox is an address. Each has an *audience*: a group the store keeps, holding a personal
//! mailbox's user and their delegates, or the group a role mailbox is linked to. Mail is
//! addressed to audiences, so everyone in one reads what is addressed to its mailbox through the
//! principal set (spec 4.14), and the audience holds Manager on the mailbox (spec 4.12). Nobody
//! changes an audience through the group commands; it changes only with its mailbox.
//!
//! The platform makes mailboxes: a personal one the first time it is needed, and a role one
//! when an Owner or Admin asks through the Mail app. The Mail container is made the first time
//! it is asked for, as the Direct container is.

use scribant_authz::OrgAction;
use scribant_model::{AnnotationId, Object, ObjectId, PrincipalId, State, builtin, validate_body};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::direct::Fixed;
use crate::error::{Result, StoreError};
use crate::field_grants;
use crate::journal::{self, AnnotationTag, Change, Reach};
use crate::objects::{self, decl_of, fetch, record_history};
use crate::people::{MAX_GROUP_NESTING, deepest_nesting, kind_of, rebuild_closure};
use crate::write::{Write, body_property};

/// A mailbox, as someone sending mail needs it: the object, and the audience mail is addressed
/// to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mailbox {
    /// The mailbox object.
    pub id: ObjectId,
    /// Its audience: the group that reads what is addressed to it.
    pub audience: PrincipalId,
}

/// A mailbox's audience as the directory shows it (decision 0065).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxEntry {
    /// The mailbox object.
    pub id: ObjectId,
    /// For a personal mailbox, its user.
    pub user: Option<PrincipalId>,
    /// For a role mailbox, its address, without the `@`.
    pub address: Option<String>,
    /// For a role mailbox, its display name.
    pub name: Option<String>,
    /// For a role mailbox, the group it is linked to (decision 0066).
    pub group: Option<PrincipalId>,
    /// For the reader's own personal mailbox, its delegates; empty for every other mailbox,
    /// whose delegates only its user sees (decision 0069).
    pub delegates: Vec<PrincipalId>,
    /// For a role mailbox with support on, the key its tickets are numbered after
    /// (decision 0103).
    pub ticket_key: Option<String>,
}

/// The name of a personal mailbox's audience: never one a group could take, since a group's
/// name cannot start with `@` once it is checked, and unique per user.
fn personal_name(user: PrincipalId) -> String {
    format!("@{user}")
}

/// The name of a role mailbox's audience: its address with an `@`, unique among mailboxes
/// through the unique group names.
fn role_name(address: &str) -> String {
    format!("{address}@")
}

/// The mailbox `audience` belongs to, if it is a mailbox's audience.
pub(crate) async fn mailbox_of(
    tx: &mut Transaction<'_, Postgres>,
    audience: PrincipalId,
) -> Result<Option<ObjectId>> {
    Ok(
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT mailbox FROM principals WHERE id = $1")
            .bind(audience.as_uuid())
            .fetch_optional(&mut **tx)
            .await?
            .flatten()
            .map(ObjectId::from_uuid),
    )
}

/// The mailbox entries of every audience in the org, for the directory.
pub(crate) async fn entries(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Vec<(PrincipalId, MailboxEntry)>> {
    let rows = sqlx::query(
        "SELECT p.id, p.mailbox, o.body->>'user' AS user_id, o.body->>'address' AS address, \
         o.body->>'name' AS name, o.body->>'group' AS group_id, \
         CASE WHEN o.body->'support' = 'true'::jsonb THEN o.body->>'ticket_key' END AS ticket_key \
         FROM principals p \
         JOIN objects o ON o.id = p.mailbox WHERE p.mailbox IS NOT NULL",
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let principal = |column: &str| -> Result<Option<PrincipalId>> {
            row.try_get::<Option<String>, _>(column)?
                .map(|p| {
                    p.parse::<PrincipalId>()
                        .map_err(|_| StoreError::Corrupt(format!("the mailbox's `{p}`")))
                })
                .transpose()
        };
        let user = principal("user_id")?;
        let group = principal("group_id")?;
        out.push((
            PrincipalId::from_uuid(row.try_get("id")?),
            MailboxEntry {
                id: ObjectId::from_uuid(row.try_get("mailbox")?),
                user,
                address: row.try_get("address")?,
                name: row.try_get("name")?,
                group,
                delegates: Vec::new(),
                ticket_key: row.try_get("ticket_key")?,
            },
        ));
    }
    Ok(out)
}

/// Refuses the generic changes to a mailbox: editing, moving, trashing, restoring, changing
/// its inheritance and sharing it (decision 0066). Its audience holds Manager on it through a
/// field, so a mailbox changes only through the functions here, which keep the two in step.
pub(crate) fn refuse_if_mailbox(object: &Object) -> Result<()> {
    if object.type_ref.name == builtin::mail_mailbox() {
        Err(StoreError::Mailbox)
    } else {
        Ok(())
    }
}

/// The most delegates a personal mailbox has (decision 0066).
pub const MAX_DELEGATES: usize = 20;

/// A change to a role mailbox: each field given is set (decision 0066).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleMailboxChange {
    /// A new address, without the `@`.
    pub address: Option<String>,
    /// A new display name.
    pub name: Option<String>,
    /// Another group to link it to, whose members then read all of it.
    pub group: Option<PrincipalId>,
    /// Support on or off: each customer's conversation in it is then a ticket (decision 0103).
    pub support: Option<bool>,
    /// The key its tickets are numbered after, such as `SUPPORT`.
    pub ticket_key: Option<String>,
}

impl Store {
    /// The org's Mail container, made now if the org has none yet. Any active member may ask.
    ///
    /// # Errors
    /// If the actor is not an active user of the org, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn mail_container(&self, ctx: &PermissionContext) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.mail_container().await?;
        write.commit().await?;
        Ok(object)
    }

    /// `user`'s personal mailbox, made now if they have none. Any active member may ask, since
    /// sending to someone needs their mailbox's audience; seeing the mailbox itself takes being
    /// in its audience, as for any object.
    ///
    /// # Errors
    /// If the actor is not an active user, `user` is not an active user of the org and has no
    /// mailbox, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn personal_mailbox(
        &self,
        ctx: &PermissionContext,
        user: PrincipalId,
    ) -> Result<Mailbox> {
        let mut write = self.write(ctx).await?;
        let mailbox = write.personal_mailbox(user).await?;
        write.commit().await?;
        Ok(mailbox)
    }

    /// Makes a role mailbox at `address`, named `name`, linked to `group`, whose members then
    /// read what is addressed to it. Only through the Mail app, by an Owner or Admin.
    ///
    /// # Errors
    /// If the Mail app is not acting, the actor may not manage groups, the address is not valid
    /// or is taken, `group` is not a group or is a mailbox's audience, nesting it would be too
    /// deep, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn create_role_mailbox(
        &self,
        ctx: &PermissionContext,
        address: &str,
        name: &str,
        group: PrincipalId,
    ) -> Result<Mailbox> {
        let mut write = self.write(ctx).await?;
        let mailbox = write.create_role_mailbox(address, name, group).await?;
        write.commit().await?;
        Ok(mailbox)
    }

    /// Changes a role mailbox's address, name or linked group (decision 0066). Linked to
    /// another group, that group's members read all of it from now on, and the old group's no
    /// longer do. Only through the Mail app, by an Owner or Admin.
    ///
    /// # Errors
    /// If the Mail app is not acting, the actor may not manage groups, `mailbox` is not a role
    /// mailbox, the address is not valid or is taken, `group` is not a group or is a mailbox's
    /// audience, nesting it would be too deep, or the database fails.
    #[tracing::instrument(skip(self, change), fields(org = %ctx.org()))]
    pub async fn update_role_mailbox(
        &self,
        ctx: &PermissionContext,
        mailbox: ObjectId,
        change: &RoleMailboxChange,
    ) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.update_role_mailbox(mailbox, change).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Sets the delegates on a personal mailbox: the people who read and send its mail with
    /// its user (spec 8.3, decision 0066). Only through the Mail app, by the mailbox's user; a
    /// delegate may take only themselves off. Returns the delegates now.
    ///
    /// # Errors
    /// If the Mail app is not acting, `mailbox` is not a personal mailbox the actor may see, the
    /// actor may not make this change, a delegate is not an active user of the org or is the
    /// user, there are more than [`MAX_DELEGATES`], or the database fails.
    #[tracing::instrument(skip(self, delegates), fields(org = %ctx.org()))]
    pub async fn set_delegates(
        &self,
        ctx: &PermissionContext,
        mailbox: ObjectId,
        delegates: &[PrincipalId],
    ) -> Result<Vec<PrincipalId>> {
        let mut write = self.write(ctx).await?;
        let now = write.set_delegates(mailbox, delegates).await?;
        write.commit().await?;
        Ok(now)
    }

    /// Records that the actor opened a mail item, for its sender (spec 8.3, decision 0066): a
    /// receipt held by the item's creator, keyed by the actor. Only the first opening is kept,
    /// and the sender's own is not. Only through the Mail app. Returns whether one was recorded
    /// now.
    ///
    /// # Errors
    /// If the Mail app is not acting, the actor cannot view the item, it is not a mail item, or
    /// the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn mail_receipt(&self, ctx: &PermissionContext, item: ObjectId) -> Result<bool> {
        let mut write = self.write(ctx).await?;
        let recorded = write.mail_receipt(item).await?;
        write.commit().await?;
        Ok(recorded)
    }
}

impl Write {
    /// The Mail container. See [`Store::mail_container`].
    pub(crate) async fn mail_container(&mut self) -> Result<Object> {
        self.fixed_container(Fixed::Mail).await
    }

    /// `user`'s personal mailbox. See [`Store::personal_mailbox`].
    pub(crate) async fn personal_mailbox(&mut self, user: PrincipalId) -> Result<Mailbox> {
        if !self.authz.subject.active {
            return Err(StoreError::Forbidden {
                action: "use the org".into(),
                object: None,
            });
        }
        let found = sqlx::query(
            "SELECT id, mailbox FROM principals WHERE name = $1 AND mailbox IS NOT NULL",
        )
        .bind(personal_name(user))
        .fetch_optional(&mut *self.tx)
        .await?;
        if let Some(row) = found {
            return Ok(Mailbox {
                id: ObjectId::from_uuid(row.try_get("mailbox")?),
                audience: PrincipalId::from_uuid(row.try_get("id")?),
            });
        }
        crate::people::require_active_user(&mut self.tx, user).await?;
        self.make_mailbox(
            personal_name(user),
            user,
            user,
            json!({ "kind": "personal", "user": user }),
        )
        .await
    }

    /// Checks that the Mail app is acting, for an Owner or Admin.
    fn require_mail_admin(&self) -> Result<()> {
        let decl = self
            .registry
            .latest(&builtin::mail_mailbox())
            .ok_or_else(|| StoreError::UnknownType(builtin::mail_mailbox().to_string()))?;
        self.authz.require_writer(decl)?;
        self.authz.require_org(OrgAction::ManageGroups)
    }

    /// Checks that `group` may be a role mailbox's linked group: a group, and not a mailbox's
    /// audience.
    async fn linkable(&mut self, group: PrincipalId) -> Result<()> {
        if kind_of(&mut self.tx, group).await?.as_deref() != Some("group") {
            return Err(StoreError::NotAGroup(group));
        }
        if mailbox_of(&mut self.tx, group).await?.is_some() {
            return Err(StoreError::MailboxMembers);
        }
        Ok(())
    }

    /// A role mailbox. See [`Store::create_role_mailbox`].
    pub(crate) async fn create_role_mailbox(
        &mut self,
        address: &str,
        name: &str,
        group: PrincipalId,
    ) -> Result<Mailbox> {
        self.require_mail_admin()?;
        self.linkable(group).await?;
        let owner = self.ctx.actor();
        self.make_mailbox(
            role_name(address),
            group,
            owner,
            json!({ "kind": "role", "group": group, "address": address, "name": name }),
        )
        .await
    }

    /// Makes a mailbox: its audience, holding `member`, and the mailbox object, whose
    /// `audience` field holds Manager on it. `body` is the mailbox's fields but its audience.
    async fn make_mailbox(
        &mut self,
        audience_name: String,
        member: PrincipalId,
        owner: PrincipalId,
        mut body: Value,
    ) -> Result<Mailbox> {
        let container = self.mail_container().await?;
        let decl = self
            .registry
            .latest(&builtin::mail_mailbox())
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(builtin::mail_mailbox().to_string()))?;
        let id = ObjectId::generate();
        let audience = PrincipalId::generate();
        body["audience"] = json!(audience);
        let valid = validate_body(&decl, &body)?;
        let inserted = sqlx::query(
            "INSERT INTO principals (id, org_id, kind, name, created_at, created_by, mailbox) \
             VALUES ($1, $2, 'group', $3, $4, $5, $6)",
        )
        .bind(audience.as_uuid())
        .bind(self.ctx.org().as_uuid())
        .bind(&audience_name)
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .bind(id.as_uuid())
        .execute(&mut *self.tx)
        .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            return Err(StoreError::InvalidName(format!(
                "a mailbox at `{audience_name}` already exists"
            )));
        }
        inserted?;
        self.set_audience(audience, &[member]).await?;
        journal::record(
            &mut self.tx,
            self.ctx.org(),
            Some(self.ctx.actor()),
            Change {
                kind: "group_created",
                object: None,
                principal: Some(audience),
                reach: Reach::Org,
                properties: None,
                details: json!({ "mailbox": id }),
            },
        )
        .await?;

        let rows =
            field_grants::split(&mut self.tx, field_grants::rows_of(&decl, &valid.body)?).await?;
        let mut path = container.path.clone();
        path.push(container.id);
        // It does not inherit, and the container grants nothing: its audience's Manager grant
        // and its owner are all that reach it.
        let object = Object {
            id,
            org: self.ctx.org(),
            type_ref: decl.type_ref.clone(),
            parent: Some(container.id),
            path,
            version: 1,
            created_at: self.now,
            created_by: self.ctx.actor(),
            modified_at: self.now,
            modified_by: self.ctx.actor(),
            owner,
            inherits: false,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: State::Live,
            trash: None,
            lifecycle_state: None,
            legal_hold: false,
            body: field_grants::stored_body(&decl, &valid.body),
        };
        objects::insert(&mut self.tx, &object, id).await?;
        objects::write_fields(&mut self.tx, &decl, &object).await?;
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
            &decl,
            &object,
            "create",
            json!({ "body": { "new": object.body } }),
        )
        .await?;
        let mut details = json!({ "type": object.type_ref, "parent": container.id });
        changed.record(&mut details);
        self.object_change("create", &object, Reach::Subtree, Vec::new(), details)
            .await?;
        tracing::info!(org = %self.ctx.org(), mailbox = %id, "mailbox created");
        Ok(Mailbox { id, audience })
    }

    /// Makes `members` the members of `audience`, and journals each change.
    async fn set_audience(&mut self, audience: PrincipalId, members: &[PrincipalId]) -> Result<()> {
        let ids: Vec<Uuid> = members.iter().map(PrincipalId::as_uuid).collect();
        let removed: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM group_members WHERE group_id = $1 AND NOT (member_id = ANY($2)) \
             RETURNING member_id",
        )
        .bind(audience.as_uuid())
        .bind(&ids)
        .fetch_all(&mut *self.tx)
        .await?;
        let added: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO group_members (org_id, group_id, member_id, added_at, added_by) \
             SELECT $1, $2, m, $4, NULL FROM unnest($3::uuid[]) AS m \
             ON CONFLICT DO NOTHING RETURNING member_id",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(audience.as_uuid())
        .bind(&ids)
        .bind(self.now)
        .fetch_all(&mut *self.tx)
        .await?;
        if removed.is_empty() && added.is_empty() {
            return Ok(());
        }
        if deepest_nesting(&mut self.tx).await? > MAX_GROUP_NESTING {
            return Err(StoreError::GroupTooDeep(MAX_GROUP_NESTING));
        }
        rebuild_closure(&mut self.tx, self.ctx.org()).await?;
        let changes = removed
            .into_iter()
            .map(|m| ("member_removed", m))
            .chain(added.into_iter().map(|m| ("member_added", m)));
        for (kind, principal) in changes {
            journal::record(
                &mut self.tx,
                self.ctx.org(),
                Some(self.ctx.actor()),
                Change {
                    kind,
                    object: None,
                    principal: Some(PrincipalId::from_uuid(principal)),
                    reach: Reach::Org,
                    properties: None,
                    details: json!({ "group": audience }),
                },
            )
            .await?;
        }
        Ok(())
    }

    /// A mailbox of `kind`, by id, and its audience. Any other object is not found.
    async fn mailbox(&mut self, id: ObjectId, kind: &str) -> Result<(Object, PrincipalId)> {
        let object = fetch(&mut self.tx, id).await?;
        if object.type_ref.name != builtin::mail_mailbox()
            || object.body.get("kind") != Some(&json!(kind))
        {
            return Err(StoreError::NotFound(id));
        }
        let audience = principal_field(&object, "audience")?
            .ok_or_else(|| StoreError::Corrupt(format!("the audience of mailbox {id}")))?;
        Ok((object, audience))
    }

    /// Changes a role mailbox. See [`Store::update_role_mailbox`].
    pub(crate) async fn update_role_mailbox(
        &mut self,
        id: ObjectId,
        change: &RoleMailboxChange,
    ) -> Result<Object> {
        self.require_mail_admin()?;
        let (object, audience) = self.mailbox(id, "role").await?;
        let mut patch = serde_json::Map::new();
        if let Some(group) = change.group
            && object.body.get("group") != Some(&json!(group))
        {
            self.linkable(group).await?;
            self.set_audience(audience, &[group]).await?;
            patch.insert("group".into(), json!(group));
        }
        if let Some(name) = &change.name
            && object.body.get("name") != Some(&json!(name))
        {
            patch.insert("name".into(), json!(name));
        }
        if let Some(address) = &change.address
            && object.body.get("address") != Some(&json!(address))
        {
            patch.insert("address".into(), json!(address));
        }
        if let Some(key) = &change.ticket_key
            && object.body.get("ticket_key") != Some(&json!(key))
        {
            patch.insert("ticket_key".into(), json!(key));
        }
        if let Some(support) = change.support
            && object
                .body
                .get("support")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                != support
        {
            // Numbered after a key, which must be given before or with it.
            if support && change.ticket_key.is_none() && object.body.get("ticket_key").is_none() {
                return Err(StoreError::InvalidName(
                    "support needs a ticket key, such as SUPPORT".into(),
                ));
            }
            patch.insert("support".into(), json!(support));
        }
        if patch.is_empty() {
            return Ok(object);
        }
        let object = self.rewrite_mailbox(object, &patch).await?;
        if let Some(address) = &change.address
            && patch.contains_key("address")
        {
            // The audience's name follows the address, which keeps addresses unique.
            let renamed = sqlx::query("UPDATE principals SET name = $2 WHERE id = $1")
                .bind(audience.as_uuid())
                .bind(role_name(address))
                .execute(&mut *self.tx)
                .await;
            if let Err(sqlx::Error::Database(e)) = &renamed
                && e.is_unique_violation()
            {
                return Err(StoreError::InvalidName(format!(
                    "a mailbox at `{address}@` already exists"
                )));
            }
            renamed?;
        }
        if ["address", "name", "support", "ticket_key"]
            .iter()
            .any(|f| patch.contains_key(*f))
        {
            // An event about the audience, so that every device fetches the directory, which
            // lists mailboxes by address and name, and support mailboxes by their key.
            journal::record(
                &mut self.tx,
                self.ctx.org(),
                Some(self.ctx.actor()),
                Change {
                    kind: "mailbox_renamed",
                    object: None,
                    principal: Some(audience),
                    reach: Reach::None,
                    properties: None,
                    details: json!({ "mailbox": id }),
                },
            )
            .await?;
        }
        Ok(object)
    }

    /// Writes `patch` into a mailbox's body as a new version, with its history and event. The
    /// caller has checked the change and keeps the audience in step.
    async fn rewrite_mailbox(
        &mut self,
        mut object: Object,
        patch: &serde_json::Map<String, Value>,
    ) -> Result<Object> {
        let decl = self
            .registry
            .latest(&object.type_ref.name)
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(object.type_ref.name.to_string()))?;
        let mut history = serde_json::Map::new();
        for (field, new) in patch {
            history.insert(
                field.clone(),
                json!({ "old": object.body.get(field), "new": new }),
            );
            object.body[field.as_str()] = new.clone();
        }
        validate_body(&decl, &object.body)?;
        object.version += 1;
        object.modified_at = self.now;
        object.modified_by = self.ctx.actor();
        sqlx::query(
            "UPDATE objects SET body = $2, version = $3, modified_at = $4, modified_by = $5 \
             WHERE id = $1",
        )
        .bind(object.id.as_uuid())
        .bind(&object.body)
        .bind(objects::version_param(object.version)?)
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .execute(&mut *self.tx)
        .await?;
        objects::write_fields(&mut self.tx, &decl, &object).await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "update",
            Value::Object(history),
        )
        .await?;
        let fields: Vec<String> = patch.keys().cloned().collect();
        self.object_change(
            "update",
            &object,
            Reach::None,
            fields.iter().map(|f| body_property(f)).collect(),
            json!({ "fields": fields }),
        )
        .await?;
        Ok(object)
    }

    /// Lets `delegate` read a personal mailbox, as a delegate of it, whoever is acting:
    /// offboarding hands the mailbox of someone who has left to their successor this way
    /// (spec 10.3). Nothing changes if they read it already.
    pub(crate) async fn add_delegate(&mut self, id: ObjectId, delegate: PrincipalId) -> Result<()> {
        let (_, audience) = self.mailbox(id, "personal").await?;
        let mut members: Vec<PrincipalId> = sqlx::query_scalar::<_, Uuid>(
            "SELECT member_id FROM group_members WHERE group_id = $1",
        )
        .bind(audience.as_uuid())
        .fetch_all(&mut *self.tx)
        .await?
        .into_iter()
        .map(PrincipalId::from_uuid)
        .collect();
        if members.contains(&delegate) {
            return Ok(());
        }
        members.push(delegate);
        self.set_audience(audience, &members).await
    }

    /// Sets a personal mailbox's delegates. See [`Store::set_delegates`].
    pub(crate) async fn set_delegates(
        &mut self,
        id: ObjectId,
        delegates: &[PrincipalId],
    ) -> Result<Vec<PrincipalId>> {
        let decl = self
            .registry
            .latest(&builtin::mail_mailbox())
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(builtin::mail_mailbox().to_string()))?;
        self.authz.require_writer(&decl)?;
        let (object, audience) = self.mailbox(id, "personal").await?;
        let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
        if !access.allows_core(scribant_authz::CoreVerb::View) {
            return Err(StoreError::NotFound(id));
        }
        let user = principal_field(&object, "user")?
            .ok_or_else(|| StoreError::Corrupt(format!("the user of mailbox {id}")))?;
        let mut wanted: Vec<PrincipalId> = delegates.to_vec();
        wanted.sort();
        wanted.dedup();
        let current: Vec<PrincipalId> = sqlx::query_scalar::<_, Uuid>(
            "SELECT member_id FROM group_members WHERE group_id = $1 AND member_id <> $2 \
             ORDER BY member_id",
        )
        .bind(audience.as_uuid())
        .bind(user.as_uuid())
        .fetch_all(&mut *self.tx)
        .await?
        .into_iter()
        .map(PrincipalId::from_uuid)
        .collect();
        let actor = self.ctx.actor();
        if actor != user {
            // A delegate may only take themselves off.
            let without: Vec<PrincipalId> =
                current.iter().copied().filter(|d| *d != actor).collect();
            if !current.contains(&actor) || wanted != without {
                return Err(StoreError::Forbidden {
                    action: "change who reads this mailbox".into(),
                    object: Some(id),
                });
            }
        }
        if wanted.len() > MAX_DELEGATES {
            return Err(StoreError::MailRefused(format!(
                "a mailbox has at most {MAX_DELEGATES} delegates"
            )));
        }
        for delegate in &wanted {
            if *delegate == user {
                return Err(StoreError::MailRefused(
                    "a mailbox's own user is not its delegate".into(),
                ));
            }
            // Someone already a delegate stays one while disabled; anyone new must be active.
            if !current.contains(delegate) {
                crate::people::require_active_user(&mut self.tx, *delegate).await?;
            }
        }
        if wanted == current {
            return Ok(current);
        }
        let mut members = vec![user];
        members.extend(&wanted);
        self.set_audience(audience, &members).await?;
        tracing::info!(org = %self.ctx.org(), mailbox = %id, delegates = wanted.len(), "delegates set");
        Ok(wanted)
    }

    /// Records a read receipt. See [`Store::mail_receipt`].
    pub(crate) async fn mail_receipt(&mut self, id: ObjectId) -> Result<bool> {
        let object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
        if !access.allows_core(scribant_authz::CoreVerb::View) {
            return Err(StoreError::NotFound(id));
        }
        if object.type_ref.name != builtin::mail_item() {
            return Err(StoreError::MailRefused(
                "only a mail item has read receipts".into(),
            ));
        }
        self.authz.require_writer(&decl)?;
        let sender = object.created_by;
        let reader = self.ctx.actor();
        if reader == sender {
            return Ok(false);
        }
        // The org may have turned receipts off (spec 10.2): then none is kept.
        let receipts: bool = sqlx::query_scalar("SELECT mail_receipts FROM orgs WHERE id = $1")
            .bind(self.ctx.org().as_uuid())
            .fetch_one(&mut *self.tx)
            .await?;
        if !receipts {
            return Ok(false);
        }
        let kind = crate::annotations::kind_of(&self.registry, &builtin::mail_receipt())?;
        let (value, _) = kind.check_value(&json!({ "at": rfc3339(self.now)? }))?;
        let annotation = AnnotationId::generate();
        let inserted = sqlx::query(
            "INSERT INTO annotations (org_id, id, object_id, kind, holder, key, shared, value, version, set_at, set_by) \
             VALUES ($1, $2, $3, $4, $5, $6, false, $7, 1, $8, $9) \
             ON CONFLICT ON CONSTRAINT annotations_identity DO NOTHING",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(annotation.as_uuid())
        .bind(object.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(sender.as_uuid())
        .bind(reader.to_string())
        .bind(&value)
        .bind(self.now)
        .bind(reader.as_uuid())
        .execute(&mut *self.tx)
        .await?
        .rows_affected()
            == 1;
        if inserted {
            self.record_annotation(
                Change {
                    kind: "annotation_set",
                    object: Some(&object),
                    principal: None,
                    reach: Reach::None,
                    properties: None,
                    details: json!({ "annotation": annotation, "kind": kind.name, "holder": sender }),
                },
                AnnotationTag {
                    id: annotation,
                    private_to: Some(sender),
                    holder: Some(sender),
                },
            )
            .await?;
        }
        Ok(inserted)
    }
}

impl Write {
    /// Marks a new mail item for each person it reaches who asked to be acted for: who holds a
    /// Mail rule, out-of-office or forwarding, can view the item, is active, and is not the
    /// sender (decision 0067). Each mark falls due at once, so the job queue calls Mail as that
    /// person. Returns how many were marked.
    pub(crate) async fn mail_delivery(&mut self, item: &Object) -> Result<usize> {
        if item.type_ref.name != builtin::mail_item() {
            return Ok(0);
        }
        let container = item
            .parent
            .ok_or_else(|| StoreError::Corrupt(format!("mail item {} has no parent", item.id)))?;
        let kinds: Vec<String> = builtin::mail_acting_kinds()
            .iter()
            .map(|k| k.as_str().to_owned())
            .collect();
        let holders: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT holder FROM annotations \
             WHERE object_id = $1 AND kind = ANY($2) AND holder IS NOT NULL ORDER BY holder",
        )
        .bind(container.as_uuid())
        .bind(&kinds)
        .fetch_all(&mut *self.tx)
        .await?;
        let decl = decl_of(&self.registry, &item.type_ref)?;
        let kind = crate::annotations::kind_of(&self.registry, &builtin::mail_delivery())?;
        let (value, _) = kind.check_value(&json!({ "at": rfc3339(self.now)? }))?;
        let mut marked = 0;
        for holder in holders.into_iter().map(PrincipalId::from_uuid) {
            if holder == self.ctx.actor() {
                continue;
            }
            // Each person's access, decided as it would be for them (spec 4.14).
            let theirs = crate::access::Authz {
                catalog: self.authz.catalog.clone(),
                subject: crate::access::load_subject(&mut self.tx, holder).await?,
                policy: self.authz.policy,
                now: self.now,
                app: None,
                archived: self.authz.archived.clone(),
            };
            if !theirs.subject.active
                || !theirs
                    .access_on(&mut self.tx, item, &decl)
                    .await?
                    .allows_core(scribant_authz::CoreVerb::View)
            {
                continue;
            }
            let annotation = AnnotationId::generate();
            let inserted = sqlx::query(
                "INSERT INTO annotations (org_id, id, object_id, kind, holder, key, shared, value, version, set_at, set_by) \
                 VALUES ($1, $2, $3, $4, $5, '', false, $6, 1, $7, $8) \
                 ON CONFLICT ON CONSTRAINT annotations_identity DO NOTHING",
            )
            .bind(self.ctx.org().as_uuid())
            .bind(annotation.as_uuid())
            .bind(item.id.as_uuid())
            .bind(kind.name.as_str())
            .bind(holder.as_uuid())
            .bind(&value)
            .bind(self.now)
            .bind(self.ctx.actor().as_uuid())
            .execute(&mut *self.tx)
            .await?
            .rows_affected()
                == 1;
            if !inserted {
                continue;
            }
            crate::jobs::enqueue(
                &mut self.tx,
                Some(self.ctx.org()),
                &crate::jobs::JobKind::Due {
                    annotation,
                    version: 1,
                },
                self.now,
            )
            .await?;
            self.record_annotation(
                Change {
                    kind: "annotation_set",
                    object: Some(item),
                    principal: None,
                    reach: Reach::None,
                    properties: None,
                    details: json!({ "annotation": annotation, "kind": kind.name, "holder": holder }),
                },
                AnnotationTag {
                    id: annotation,
                    private_to: Some(holder),
                    holder: Some(holder),
                },
            )
            .await?;
            marked += 1;
        }
        Ok(marked)
    }
}

/// A principal field of an object's body.
fn principal_field(object: &Object, field: &str) -> Result<Option<PrincipalId>> {
    object
        .body
        .get(field)
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_str()
                .and_then(|p| p.parse().ok())
                .ok_or_else(|| StoreError::Corrupt(format!("`{field}` of {}", object.id)))
        })
        .transpose()
}

/// A time as the datetime fields store it.
pub(crate) fn rfc3339(at: time::OffsetDateTime) -> Result<String> {
    at.format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| StoreError::Corrupt(format!("a time: {e}")))
}
