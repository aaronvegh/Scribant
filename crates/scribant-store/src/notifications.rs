//! Notifications (spec 8.6, decision 0033): who is told what, and how.
//!
//! A notification is a private annotation of kind `coldline.notification` on what it is about,
//! held by the person notified, so that it syncs to their devices alone, goes from them when
//! they can no longer view its object, and is never seen by anyone else (decision 0028). The
//! store writes one in the transaction that causes it:
//!
//! - **a mention** of a person or a group they are in, in rich text added to a body;
//! - **a share**: an explicit grant to them or a group they are in;
//! - **an app's** notification, through the SDK's `notify` (spec 7.3);
//! - **a message** posted through the SDK's `messaging`, to the audiences the app names, for
//!   a [`Reason`] (decision 0053).
//!
//! Nobody is notified of their own doing, of anything they cannot view at that moment, or
//! while they are disabled, and nobody is told twice about one change. A person's levels
//! decide whether a mention, a message or an app's notification reaches them: the nearest
//! container that has one, from the object up, and otherwise `mentions`; `nothing` silences
//! all of them, and only `everything` lets [`Reason::Activity`] through. A share always
//! reaches them. Each
//! notification alerts unless it falls in its holder's quiet hours, in their time zone; a
//! device of theirs that they have muted never alerts (the client and, later, push apply that).

use std::collections::{BTreeMap, BTreeSet};

use scribant_authz::CoreVerb;
use scribant_model::{
    Annotation, AnnotationId, Namespace, Object, ObjectId, PrincipalId, TypeName, builtin,
};
use serde_json::{Map, Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::Store;
use crate::access::{Authz, load_subject};
use crate::annotations::{annotation, annotation_columns};
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{AnnotationTag, Change, Reach};
use crate::objects::{decl_of, fetch, require_live};
use crate::write::Write;

/// How many people or groups one app notification may name.
pub const MAX_RECIPIENTS: usize = 100;

/// The longest title an app may give a notification, in characters.
pub const MAX_TITLE_CHARS: usize = 200;

/// The longest text an app may give a notification, in characters.
pub const MAX_TEXT_CHARS: usize = 1000;

/// How long notifications are kept after they were last changed (decision 0033).
pub const NOTIFICATION_DAYS: u32 = 30;

/// What caused a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Trigger {
    /// A mention in rich text.
    Mention,
    /// A grant made to them.
    Share,
    /// An app, through the SDK.
    App {
        /// The app's namespace.
        app: Namespace,
        /// Its title.
        title: String,
        /// Its text, if any.
        text: Option<String>,
    },
    /// A message, for a reason its app gave.
    Message(Reason),
    /// Something the actor asked to be told of, as an app tells them (decision 0056).
    Remind(Remind),
    /// Something those who run the org, or who manage what it is about, are told of (spec
    /// 4.11, 10.1).
    Org {
        /// What.
        notice: OrgNotice,
        /// Who it is about, named in the notification in place of whoever is acting: the
        /// person whose device waits, or who asked for access. They are not told.
        about: PrincipalId,
    },
}

/// What the org's Owners and Admins are told of, as those who run it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum OrgNotice {
    /// A new device of theirs waits to be approved (spec 5.3, 10.2).
    DeviceWaiting,
    /// They took emergency access to something (spec 4.11).
    EmergencyAccess,
    /// They ask for emergency access, which waits for a second Owner or Admin (spec 10.2).
    EmergencyRequest,
}

impl OrgNotice {
    /// The word a notification carries for it.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::DeviceWaiting => "device_waiting",
            Self::EmergencyAccess => "emergency_access",
            Self::EmergencyRequest => "emergency_request",
        }
    }
}

/// What an app tells the person it acts for, as they asked (decision 0056).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Remind {
    /// A reminder they set fell due.
    Reminder,
    /// Something they scheduled could not be done, such as a message sent later.
    NotSent,
}

impl Remind {
    /// The word a notification carries for it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reminder => "reminder",
            Self::NotSent => "not_sent",
        }
    }
}

/// Why a message notifies someone (decision 0053).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// `@here` or `@channel`.
    Mention,
    /// A direct message to them.
    Message,
    /// A reply in a thread they take part in.
    Reply,
    /// A new message where they asked to hear of everything.
    Activity,
    /// New mail addressed to them (decision 0066).
    Mail,
}

impl Reason {
    /// The word a notification carries for it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mention => "mention",
            Self::Message => "message",
            Self::Reply => "reply",
            Self::Activity => "activity",
            Self::Mail => "mail",
        }
    }
}

/// A person's level on a container (spec 8.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Everything,
    Mentions,
    Nothing,
}

/// Quiet hours, as a person set them.
struct Quiet {
    from: jiff::civil::Time,
    to: jiff::civil::Time,
    zone: jiff::tz::TimeZone,
}

fn corrupt(what: &str, detail: impl std::fmt::Display) -> StoreError {
    StoreError::Corrupt(format!("{what}: {detail}"))
}

fn clock(text: &str) -> Option<jiff::civil::Time> {
    let (h, m) = text.split_once(':')?;
    jiff::civil::Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

/// Checks a change a person makes to one of the notification kinds, beyond its fields:
///
/// - a notification is only ever marked read or unread: the store makes them, and nobody
///   changes what one says;
/// - a level goes only on a container;
/// - settings name a time zone the server knows, and give quiet hours whole.
pub(crate) fn check_annotation(
    registry: &scribant_model::TypeRegistry,
    object: &Object,
    kind: &TypeName,
    existing: Option<&Value>,
    value: &Value,
) -> Result<()> {
    let refused = |why: &str| StoreError::AnnotationRefused(why.to_owned());
    if *kind == builtin::notification() {
        let without_read = |v: &Value| {
            let mut v = v.clone();
            if let Some(map) = v.as_object_mut() {
                map.remove("read");
            }
            v
        };
        return match existing {
            Some(existing) if without_read(existing) == without_read(value) => Ok(()),
            Some(_) => Err(refused("a notification can only be marked read or unread")),
            None => Err(refused("notifications are made by Scribant, not set")),
        };
    }
    if *kind == builtin::notification_level() {
        let decl = decl_of(registry, &object.type_ref)?;
        if !decl.is_container() {
            return Err(refused("a notification level goes on a container"));
        }
    }
    if *kind == builtin::notification_settings() {
        return check_settings(value);
    }
    if *kind == builtin::mail_outgoing() {
        return Err(refused(
            "what happened to mail sent outside is recorded by Scribant",
        ));
    }
    if *kind == builtin::mail_report() {
        return Err(refused("which tickets report an issue is kept by Scribant"));
    }
    if *kind == builtin::mail_released() {
        // Only held mail is let through, and once (decision 0098).
        if object.body.get("quarantine").is_none_or(Value::is_null) {
            return Err(refused("only quarantined mail can be released"));
        }
        if existing.is_some() {
            return Err(refused("this mail was released already"));
        }
    }
    if *kind == builtin::mail_discarded() {
        // Only held mail is deleted so, before anyone lets it through (decision 0100).
        if object.body.get("quarantine").is_none_or(Value::is_null) {
            return Err(refused(
                "only quarantined mail can be deleted from the quarantine",
            ));
        }
    }
    Ok(())
}

/// Checks a `coldline.notification_settings` value beyond its fields: a time zone the server
/// knows, and quiet hours given whole.
fn check_settings(value: &Value) -> Result<()> {
    let refused = |why: &str| StoreError::AnnotationRefused(why.to_owned());
    if let Some(zone) = value.get("time_zone").and_then(Value::as_str) {
        jiff::tz::TimeZone::get(zone)
            .map_err(|_| refused("`time_zone` is not a known time zone"))?;
    }
    match (value.get("quiet_from"), value.get("quiet_to")) {
        (Some(_), Some(_)) | (None, None) => Ok(()),
        _ => Err(refused("quiet hours need both `quiet_from` and `quiet_to`")),
    }
}

impl Quiet {
    fn read(settings: &Value) -> Option<Self> {
        let from = clock(settings.get("quiet_from")?.as_str()?)?;
        let to = clock(settings.get("quiet_to")?.as_str()?)?;
        let zone = settings
            .get("time_zone")
            .and_then(Value::as_str)
            .and_then(|z| jiff::tz::TimeZone::get(z).ok())
            .unwrap_or(jiff::tz::TimeZone::UTC);
        Some(Self { from, to, zone })
    }

    /// Whether `now` falls in the quiet hours: from `from` up to `to`, across midnight when
    /// `to` comes first. Equal times mean none.
    fn holds(&self, now: time::OffsetDateTime) -> bool {
        let Ok(at) = jiff::Timestamp::from_second(now.unix_timestamp()) else {
            return false;
        };
        let local = at.to_zoned(self.zone.clone()).time();
        if self.from <= self.to {
            self.from <= local && local < self.to
        } else {
            local >= self.from || local < self.to
        }
    }
}

impl Write {
    /// The users among `principals`, groups expanded to their members.
    async fn users_among(&mut self, principals: &[PrincipalId]) -> Result<BTreeSet<PrincipalId>> {
        let ids: Vec<Uuid> = principals.iter().map(PrincipalId::as_uuid).collect();
        let rows = sqlx::query(
            "SELECT id FROM principals WHERE id = ANY($1) AND kind = 'user' \
             UNION SELECT c.principal_id FROM principal_closure c \
             JOIN principals p ON p.id = c.principal_id AND p.kind = 'user' \
             WHERE c.group_id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(&mut *self.tx)
        .await?;
        rows.iter()
            .map(|r| Ok(PrincipalId::from_uuid(r.try_get(0)?)))
            .collect()
    }

    /// `user`'s own annotations of `kind` on `objects`, by object.
    async fn own(
        &mut self,
        user: PrincipalId,
        kind: &TypeName,
        objects: &[ObjectId],
    ) -> Result<BTreeMap<ObjectId, Value>> {
        let ids: Vec<Uuid> = objects.iter().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query(
            "SELECT object_id, value FROM annotations WHERE kind = $1 AND holder = $2 AND object_id = ANY($3)",
        )
        .bind(kind.as_str())
        .bind(user.as_uuid())
        .bind(ids)
        .fetch_all(&mut *self.tx)
        .await?;
        rows.iter()
            .map(|r| {
                Ok((
                    ObjectId::from_uuid(r.try_get("object_id")?),
                    r.try_get("value")?,
                ))
            })
            .collect()
    }

    /// `user`'s level for `object`: the nearest container's, from the object up.
    async fn level(&mut self, user: PrincipalId, object: &Object) -> Result<Level> {
        let mut chain = object.path.clone();
        chain.push(object.id);
        let levels = self
            .own(user, &builtin::notification_level(), &chain)
            .await?;
        for id in chain.iter().rev() {
            if let Some(level) = levels
                .get(id)
                .and_then(|v| v.get("level"))
                .and_then(Value::as_str)
            {
                return match level {
                    "everything" => Ok(Level::Everything),
                    "mentions" => Ok(Level::Mentions),
                    "nothing" => Ok(Level::Nothing),
                    other => Err(corrupt("notification level", other)),
                };
            }
        }
        Ok(Level::Mentions)
    }

    /// Whether a notification to `user` now should alert: not in their quiet hours.
    async fn alerts(&mut self, user: PrincipalId, root: ObjectId) -> Result<bool> {
        let settings = self
            .own(user, &builtin::notification_settings(), &[root])
            .await?;
        Ok(!settings
            .get(&root)
            .and_then(Quiet::read)
            .is_some_and(|quiet| quiet.holds(self.now)))
    }

    /// What a notification to `user` holds: why it was made, by whom, and whether it alerts.
    async fn notification_value(
        &mut self,
        user: PrincipalId,
        root: ObjectId,
        trigger: &Trigger,
    ) -> Result<(&'static str, Map<String, Value>)> {
        let mut value = Map::new();
        let (name, extra) = match trigger {
            Trigger::Mention => ("mention", None),
            Trigger::Share => ("share", None),
            Trigger::App { app, title, text } => ("app", Some((app, title, text))),
            Trigger::Message(reason) => (reason.as_str(), None),
            Trigger::Remind(remind) => (remind.as_str(), None),
            Trigger::Org { notice, .. } => (notice.as_str(), None),
        };
        value.insert("trigger".into(), json!(name));
        let actor = match trigger {
            Trigger::Org { about, .. } => *about,
            _ => self.ctx.actor(),
        };
        value.insert("actor".into(), json!(actor));
        if let Some((app, title, text)) = extra {
            value.insert("app".into(), json!(app.as_str()));
            value.insert("title".into(), json!(title));
            if let Some(text) = text {
                value.insert("text".into(), json!(text));
            }
        }
        value.insert("alert".into(), json!(self.alerts(user, root).await?));
        Ok((name, value))
    }

    /// Notifies `principals` (people, or groups for their members) about `object`, as decided
    /// in the module's comment. Returns how many were notified.
    pub(crate) async fn notify(
        &mut self,
        object: &Object,
        principals: &[PrincipalId],
        trigger: &Trigger,
    ) -> Result<usize> {
        if principals.is_empty() {
            return Ok(0);
        }
        let mut users = self.users_among(principals).await?;
        // People are not told of what they do, except what they asked to be told of.
        if !matches!(trigger, Trigger::Remind(_)) {
            users.remove(&self.ctx.actor());
        }
        if let Trigger::Org { about, .. } = trigger {
            users.remove(about);
        }
        users.retain(|u| !self.notified.contains(&(object.id, *u)));
        if users.is_empty() {
            return Ok(0);
        }
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let kind = self
            .registry
            .kind(&builtin::notification())
            .cloned()
            .ok_or_else(|| StoreError::UnknownKind(builtin::notification().to_string()))?;
        let root = object.path.first().copied().unwrap_or(object.id);
        let mut notified = 0;
        for user in users {
            // Each person's access, decided as it would be for them (spec 4.14).
            let theirs = Authz {
                catalog: self.authz.catalog.clone(),
                subject: load_subject(&mut self.tx, user).await?,
                policy: self.authz.policy,
                now: self.now,
                app: None,
                archived: self.authz.archived.clone(),
            };
            if !theirs.subject.active
                || !theirs
                    .access_on(&mut self.tx, object, &decl)
                    .await?
                    .allows_core(CoreVerb::View)
            {
                continue;
            }
            let reaches = match trigger {
                // They asked for it, so it reaches them however quiet the place is.
                // They asked for it, or it is theirs to act on as one who runs the org.
                Trigger::Share | Trigger::Remind(_) | Trigger::Org { .. } => true,
                Trigger::Message(Reason::Activity) => {
                    self.level(user, object).await? == Level::Everything
                }
                _ => self.level(user, object).await? != Level::Nothing,
            };
            if !reaches {
                continue;
            }
            let (name, value) = self.notification_value(user, root, trigger).await?;
            let alerts = value.get("alert").and_then(Value::as_bool) == Some(true);
            let (value, _) = kind.check_value(&Value::Object(value))?;
            let id = AnnotationId::generate();
            sqlx::query(
                "INSERT INTO annotations (org_id, id, object_id, kind, holder, key, shared, value, version, set_at, set_by) \
                 VALUES ($1, $2, $3, $4, $5, $6, false, $7, 1, $8, $9)",
            )
            .bind(self.ctx.org().as_uuid())
            .bind(id.as_uuid())
            .bind(object.id.as_uuid())
            .bind(kind.name.as_str())
            .bind(user.as_uuid())
            .bind(id.to_string())
            .bind(&value)
            .bind(self.now)
            .bind(self.ctx.actor().as_uuid())
            .execute(&mut *self.tx)
            .await?;
            self.record_annotation(
                Change {
                    kind: "annotation_set",
                    object: Some(object),
                    principal: None,
                    reach: Reach::None,
                    properties: None,
                    // Ids and the trigger, never the text (decision 0009).
                    details: json!({ "annotation": id, "kind": kind.name, "holder": user, "trigger": name }),
                },
                AnnotationTag {
                    id,
                    private_to: Some(user),
                    holder: Some(user),
                },
            )
            .await?;
            // One that alerts may go to their phones, once the change commits (decision 0144).
            if alerts {
                crate::jobs::enqueue(
                    &mut self.tx,
                    Some(self.ctx.org()),
                    &crate::jobs::JobKind::Push(id),
                    self.now,
                )
                .await?;
            }
            self.notified.insert((object.id, user));
            notified += 1;
        }
        Ok(notified)
    }
}

/// A notification, as `notifications.fetch` returns it to its holder (spec 5.10).
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    /// The annotation that holds it.
    pub annotation: Annotation,
    /// What it is about, as the holder may see it now.
    pub object: Object,
    /// The name of who caused it, as the directory shows them: none for someone the directory
    /// does not show, such as an outside contact.
    pub actor_name: Option<String>,
    /// How many of the holder's notifications are unread, this one among them if it is, about
    /// what is still there: one about what was deleted can no longer be marked read.
    pub unread: u32,
}

impl Write {
    /// Tells everyone who runs the org, its Owners and Admins, of `notice` about `about`
    /// (spec 4.11, 10.1), but for `about` and whoever is acting. The notification is on the
    /// org's root, which every member views; what it is about is in the console. Returns how
    /// many were told.
    pub(crate) async fn tell_admins(
        &mut self,
        notice: OrgNotice,
        about: PrincipalId,
    ) -> Result<usize> {
        let admins: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT user_id FROM org_role_assignments WHERE role IN ('owner', 'admin')",
        )
        .fetch_all(&mut *self.tx)
        .await?;
        let admins: Vec<PrincipalId> = admins.into_iter().map(PrincipalId::from_uuid).collect();
        let root: Uuid = sqlx::query_scalar("SELECT root_id FROM orgs WHERE id = $1")
            .bind(self.ctx.org().as_uuid())
            .fetch_one(&mut *self.tx)
            .await?;
        let root = crate::objects::fetch(&mut self.tx, ObjectId::from_uuid(root)).await?;
        self.notify(&root, &admins, &Trigger::Org { notice, about })
            .await
    }
}

impl Store {
    /// Notifies `recipients` about `object` for an app (spec 7.3): each who can view it, has
    /// not silenced it, and is not the actor. The actor must be able to view it; one they
    /// cannot is not found. Says nothing of who was notified, which would tell the actor who
    /// can view it.
    ///
    /// # Errors
    /// If the object does not exist or the actor cannot view it, is not live, or the title,
    /// text or recipients are out of bounds.
    pub async fn notify_for_app(
        &self,
        ctx: &PermissionContext,
        app: &Namespace,
        object: ObjectId,
        recipients: &[PrincipalId],
        title: &str,
        text: Option<&str>,
    ) -> Result<()> {
        let out_of_bounds = |why: String| StoreError::AnnotationRefused(why);
        if recipients.is_empty() || recipients.len() > MAX_RECIPIENTS {
            return Err(out_of_bounds(format!(
                "a notification names 1 to {MAX_RECIPIENTS} people or groups"
            )));
        }
        if title.trim().is_empty() || title.chars().count() > MAX_TITLE_CHARS {
            return Err(out_of_bounds(format!(
                "a notification's title has 1 to {MAX_TITLE_CHARS} characters"
            )));
        }
        if text.is_some_and(|t| t.chars().count() > MAX_TEXT_CHARS) {
            return Err(out_of_bounds(format!(
                "a notification's text has at most {MAX_TEXT_CHARS} characters"
            )));
        }
        let mut write = self.write(ctx).await?;
        let target = fetch(&mut write.tx, object).await?;
        let decl = decl_of(&write.registry, &target.type_ref)?;
        let access = write.authz.access_on(&mut write.tx, &target, &decl).await?;
        if !access.allows_core(CoreVerb::View) {
            return Err(StoreError::NotFound(object));
        }
        require_live(&target)?;
        write
            .notify(
                &target,
                recipients,
                &Trigger::App {
                    app: app.clone(),
                    title: title.to_owned(),
                    text: text.map(str::to_owned),
                },
            )
            .await?;
        write.commit().await
    }

    /// Tells the actor about `object`, as they asked (decision 0056): a reminder they set, or
    /// something they scheduled that could not be done. It reaches them whatever their level
    /// there, while they can view the object; if they no longer can, or it is gone, nothing
    /// is said.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn remind(
        &self,
        ctx: &PermissionContext,
        object: ObjectId,
        remind: Remind,
    ) -> Result<()> {
        let mut write = self.write(ctx).await?;
        let target = match fetch(&mut write.tx, object).await {
            Ok(target) => target,
            Err(StoreError::NotFound(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        if target.state != scribant_model::State::Live {
            return Ok(());
        }
        write
            .notify(&target, &[ctx.actor()], &Trigger::Remind(remind))
            .await?;
        write.commit().await
    }

    /// One of the actor's notifications, by its id, with its object, for a device to show it
    /// (spec 5.10). Only while the actor can still view the object; otherwise, as for any
    /// notification that is not theirs, not found.
    ///
    /// # Errors
    /// [`StoreError::NoSuchNotification`] if there is none they may see.
    pub async fn notification(
        &self,
        ctx: &PermissionContext,
        id: AnnotationId,
    ) -> Result<Notification> {
        let mut reader = self.reader(ctx).await?;
        let row = sqlx::query(concat!(
            "SELECT ",
            annotation_columns!(),
            " FROM annotations a WHERE a.id = $1 AND a.kind = $2 AND a.holder = $3"
        ))
        .bind(id.as_uuid())
        .bind(builtin::notification().as_str())
        .bind(ctx.actor().as_uuid())
        .fetch_optional(&mut *reader.tx)
        .await?;
        let Some(row) = row else {
            return Err(StoreError::NoSuchNotification(id));
        };
        let annotation = annotation(&row)?;
        let object = match fetch(&mut reader.tx, annotation.object).await {
            Ok(object) => object,
            Err(StoreError::NotFound(_)) => return Err(StoreError::NoSuchNotification(id)),
            Err(error) => return Err(error),
        };
        let object = reader
            .viewable_among(vec![object])
            .await?
            .into_values()
            .next()
            .ok_or(StoreError::NoSuchNotification(id))?;
        // As the directory shows people and groups (spec 4.8): never an outside contact.
        let actor = annotation
            .value
            .get("actor")
            .and_then(Value::as_str)
            .and_then(|actor| Uuid::parse_str(actor).ok());
        let actor_name = match actor {
            Some(actor) => {
                sqlx::query_scalar::<_, String>(
                    "SELECT name FROM principals WHERE id = $1 AND kind IN ('user', 'group')",
                )
                .bind(actor)
                .fetch_optional(&mut *reader.tx)
                .await?
            }
            None => None,
        };
        let unread: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM annotations a \
             JOIN objects o ON o.org_id = a.org_id AND o.id = a.object_id AND o.state = 'live' \
             WHERE a.kind = $1 AND a.holder = $2 \
             AND coalesce(a.value->>'read', 'false') <> 'true'",
        )
        .bind(builtin::notification().as_str())
        .bind(ctx.actor().as_uuid())
        .fetch_one(&mut *reader.tx)
        .await?;
        reader.finish().await?;
        Ok(Notification {
            annotation,
            object,
            actor_name,
            unread: u32::try_from(unread).unwrap_or(u32::MAX),
        })
    }

    /// Removes notifications nobody has changed for [`NOTIFICATION_DAYS`], with an event for
    /// each, so that their holders' devices forget them too. At most `limit` at a time.
    /// Returns how many it removed.
    pub(crate) async fn purge_notifications(
        &self,
        org: scribant_model::OrgId,
        limit: u32,
    ) -> Result<u64> {
        let (mut tx, _) = self.begin_write(org).await?;
        let rows = sqlx::query(
            "DELETE FROM annotations WHERE id IN (\
               SELECT id FROM annotations WHERE kind = $1 \
               AND set_at <= coldline_now() - make_interval(days => $2) LIMIT $3) \
             RETURNING id, object_id, holder",
        )
        .bind(builtin::notification().as_str())
        .bind(i32::try_from(NOTIFICATION_DAYS).unwrap_or(i32::MAX))
        .bind(i64::from(limit))
        .fetch_all(&mut *tx)
        .await?;
        for row in &rows {
            let id = AnnotationId::from_uuid(row.try_get("id")?);
            let holder: Option<Uuid> = row.try_get("holder")?;
            let holder = holder.map(PrincipalId::from_uuid);
            let object = fetch(&mut tx, ObjectId::from_uuid(row.try_get("object_id")?)).await?;
            crate::journal::record_tagged(
                &mut tx,
                org,
                None,
                Change {
                    kind: "annotation_cleared",
                    object: Some(&object),
                    principal: None,
                    reach: Reach::None,
                    properties: None,
                    details: json!({ "annotation": id, "kind": builtin::notification(), "holder": holder }),
                },
                Some(AnnotationTag {
                    id,
                    private_to: holder,
                    holder,
                }),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(rows.len() as u64)
    }
}
