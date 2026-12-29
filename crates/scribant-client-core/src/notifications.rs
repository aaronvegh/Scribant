//! Notifications on the client (spec 8.6, decision 0033).
//!
//! The server decides who is notified and records each notification as a private annotation
//! of the person notified, so it arrives by sync like everything else, and goes when the
//! person can no longer view what it is about. The client lists them, marks them read and
//! clears them, keeps the user's levels and settings, and raises [`Change::Notified`] for
//! those that arrive and should alert.

use std::collections::HashSet;
use std::rc::Rc;

use scribant_model::{Annotation, AnnotationId, ObjectId, PrincipalId, builtin};
use serde_json::{Map, Value, json};

use crate::client::Account;
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::outbox::rfc3339;
use crate::store::LocalStore;
use crate::view::{
    AnnotationView, Change, NotificationLevelView, NotificationSettingsView, NotificationView,
};

/// The levels a container may have.
const LEVELS: [&str; 3] = ["everything", "mentions", "nothing"];
/// The level where none is set (decision 0033).
const DEFAULT_LEVEL: &str = "mentions";

fn parse_notification(id: &str) -> Result<AnnotationId> {
    id.parse()
        .map_err(|_| ClientError::NotAllowed(format!("{id:?} is not a notification id")))
}

fn parse_object(id: &str) -> Result<ObjectId> {
    id.parse()
        .map_err(|_| ClientError::NotAllowed(format!("{id:?} is not an object id")))
}

fn text(value: &Value, field: &str) -> Option<String> {
    value.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn flag(value: &Value, field: &str) -> bool {
    value.get(field).and_then(Value::as_bool).unwrap_or(false)
}

/// When a notification was made: its id is a version 7 UUID, which begins with the time.
fn made_at(id: &str) -> String {
    id.parse::<uuid::Uuid>()
        .ok()
        .and_then(|u| u.get_timestamp())
        .map(|t| {
            let (secs, nanos) = t.to_unix();
            let at = i128::from(secs) * 1_000_000_000 + i128::from(nanos);
            time::OffsetDateTime::from_unix_timestamp_nanos(at).map(rfc3339)
        })
        .and_then(std::result::Result::ok)
        .unwrap_or_default()
}

pub(crate) fn view(object: ObjectId, a: &AnnotationView) -> NotificationView {
    NotificationView {
        id: a.key.clone(),
        object: object.to_string(),
        trigger: text(&a.value, "trigger").unwrap_or_default(),
        app: text(&a.value, "app"),
        actor: text(&a.value, "actor"),
        title: text(&a.value, "title"),
        text: text(&a.value, "text"),
        alert: flag(&a.value, "alert"),
        read: flag(&a.value, "read"),
        at: made_at(&a.key),
        pending: a.pending,
    }
}

fn arrived_view(a: &Annotation) -> NotificationView {
    view(
        a.object,
        &AnnotationView {
            id: Some(a.id.to_string()),
            kind: a.kind.as_str().to_owned(),
            holder: a.holder.map(|h| h.to_string()),
            key: a.key.clone(),
            value: a.value.clone(),
            version: a.version,
            set_at: rfc3339(a.set_at),
            set_by: a.set_by.to_string(),
            pending: false,
        },
    )
}

/// The user's settings annotation on the org root, as held, if any.
fn settings_value(shared: &Shared) -> Result<Option<(ObjectId, Value)>> {
    let Some(root) = org_root(shared)? else {
        return Ok(None);
    };
    let user = shared.record()?.user;
    let kind = builtin::notification_settings();
    let held = shared.with_store(|s| s.annotations_view(root, user))?;
    Ok(Some((
        root,
        held.into_iter()
            .find(|a| a.kind == kind.as_str())
            .map_or_else(|| Value::Object(Map::new()), |a| a.value),
    )))
}

pub(crate) fn org_root(shared: &Shared) -> Result<Option<ObjectId>> {
    shared
        .with_store(|s| Ok(s.directory()?.and_then(|d| d.root().map(str::to_owned))))?
        .map(|root| {
            root.parse()
                .map_err(|_| ClientError::Protocol("the directory's root is not an id".into()))
        })
        .transpose()
}

/// The level the user set on `container` itself, with their changes not yet final, or `None`
/// if it follows the container above (spec 8.6).
pub(crate) fn level_of(shared: &Shared, container: ObjectId) -> Result<Option<String>> {
    let user = shared.record()?.user;
    let kind = builtin::notification_level();
    Ok(shared
        .with_store(|s| s.annotations_view(container, user))?
        .into_iter()
        .find(|a| a.kind == kind.as_str())
        .and_then(|a| text(&a.value, "level")))
}

/// The level the user set on `container`, and the one it follows: the nearest set above it,
/// or `mentions` with none, as the server decides (decision 0033).
pub(crate) fn level_view(shared: &Shared, container: ObjectId) -> Result<NotificationLevelView> {
    let path = shared
        .with_store(|s| s.object(container))?
        .map(|o| o.path)
        .unwrap_or_default();
    let mut inherited = None;
    for ancestor in path.into_iter().rev() {
        if let Some(level) = level_of(shared, ancestor)? {
            inherited = Some(level);
            break;
        }
    }
    Ok(NotificationLevelView {
        level: level_of(shared, container)?,
        inherited: inherited.unwrap_or_else(|| DEFAULT_LEVEL.to_owned()),
    })
}

/// The user's notification settings in the org, with their changes not yet final.
pub(crate) fn settings_view(shared: &Shared) -> Result<NotificationSettingsView> {
    let this_device_muted = muted(shared)?;
    let value = settings_value(shared)?.map(|(_, v)| v).unwrap_or_default();
    Ok(NotificationSettingsView {
        quiet_from: text(&value, "quiet_from"),
        quiet_to: text(&value, "quiet_to"),
        time_zone: text(&value, "time_zone"),
        this_device_muted,
    })
}

/// Whether the user has muted this device.
fn muted(shared: &Shared) -> Result<bool> {
    let device = shared.record()?.device.to_string();
    Ok(settings_value(shared)?.is_some_and(|(_, value)| {
        value
            .get("muted_devices")
            .and_then(Value::as_array)
            .is_some_and(|devices| devices.iter().any(|d| d.as_str() == Some(&device)))
    }))
}

/// Applies something sync delivered with `apply`, and tells the UI of the notifications it
/// brought that should alert (decision 0033): the user's own, new to this device, unread,
/// made to alert (not in quiet hours), with this device not muted. Whatever delivered them, an
/// event, a snapshot or an object the user has gained, they are one alert. The account's first
/// sync never alerts: what it brings is not new, only new here.
pub(crate) fn applying(
    shared: &Rc<Shared>,
    apply: impl FnOnce(&mut LocalStore) -> Result<()>,
) -> Result<()> {
    let kind = builtin::notification();
    let (first, before) = shared.with_store(|s| {
        let held: HashSet<AnnotationId> = s
            .annotations_of_kind(kind.as_str())?
            .into_iter()
            .map(|a| a.id)
            .collect();
        Ok((s.cursor()? == 0, held))
    })?;
    shared.with_store(apply)?;
    if first {
        return Ok(());
    }
    let user = shared.record()?.user;
    let mut alerting: Vec<Annotation> = shared
        .with_store(|s| s.annotations_of_kind(kind.as_str()))?
        .into_iter()
        .filter(|a| {
            !before.contains(&a.id)
                && a.holder == Some(user)
                && flag(&a.value, "alert")
                && !flag(&a.value, "read")
        })
        .collect();
    if alerting.is_empty() || muted(shared)? {
        return Ok(());
    }
    alerting.sort_by_key(|a| a.id);
    let Some(latest) = alerting.last() else {
        return Ok(());
    };
    tracing::debug!(account = %shared.id(), count = alerting.len(), "notifications arrived");
    shared.changed(Change::Notified {
        account: shared.id().to_owned(),
        count: u32::try_from(alerting.len()).unwrap_or(u32::MAX),
        latest: arrived_view(latest),
    });
    Ok(())
}

impl Account {
    /// The user's notifications, newest first, with their changes not yet final shown.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn notifications(&self) -> Result<Vec<NotificationView>> {
        self.handle
            .call(|shared| crate::live::notifications(shared))
            .await
    }

    /// The notification `id`'s annotation, held here.
    async fn notification(&self, id: &str) -> Result<Annotation> {
        let id = parse_notification(id)?;
        self.handle
            .call(move |shared| {
                shared
                    .with_store(|s| s.annotation(id))?
                    .filter(|a| a.kind == builtin::notification())
                    .ok_or_else(|| ClientError::NotAllowed(format!("no notification {id} here")))
            })
            .await
    }

    /// Marks a notification read or unread.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the device does not hold it; or as [`Account::annotate`].
    pub async fn mark_notification(&self, id: &str, read: bool) -> Result<()> {
        let held = self.notification(id).await?;
        let mut value = held.value;
        if let Value::Object(fields) = &mut value {
            fields.insert("read".into(), json!(read));
        }
        self.annotate(
            &held.object.to_string(),
            builtin::notification().as_str(),
            &held.key,
            value,
        )
        .await
    }

    /// Marks read the user's unread notifications on `object` and on everything under it, as
    /// when they open a thread and so read its replies (decision 0088), or open what a
    /// notification is about (decision 0145). Returns how many it marked; none is marked
    /// twice, so it may be called whenever what is open changes.
    ///
    /// # Errors
    /// If `object` is not an id, the store cannot be read, or the outbox cannot be written.
    pub async fn read_notifications_under(&self, object: &str) -> Result<u32> {
        let object = parse_object(object)?;
        self.read_notifications_where(move |on| on.id == object || on.path.contains(&object))
            .await
    }

    /// Marks read the user's unread notifications about what they have already seen (decision
    /// 0145): a conversation's message at or before their read mark, and mail they have read.
    /// Reading marks them as it happens, but not those made before it did, or read on a device
    /// that did not yet. Returns how many it marked. Each is marked once in a run of the app,
    /// so a mark the server refuses is not sent again, and it may be called whenever the
    /// notifications change. Notifications about what was deleted are not shown at all.
    ///
    /// # Errors
    /// If the store cannot be read or the outbox cannot be written.
    pub async fn read_seen_notifications(&self) -> Result<u32> {
        self.read_notifications_seen(seen, true).await
    }

    /// Marks read the user's unread notifications whose object passes `about`, an object the
    /// device holds. Returns how many it marked.
    pub(crate) async fn read_notifications_where(
        &self,
        about: impl Fn(&scribant_model::Object) -> bool + Send + 'static,
    ) -> Result<u32> {
        self.read_notifications_seen(move |_, _, on| Ok(about(on)), false)
            .await
    }

    /// Marks read the user's unread notifications whose object passes `about`, given the store
    /// and the user, for an object the device holds. With `once`, none this run has marked so
    /// before. Returns how many it marked.
    async fn read_notifications_seen(
        &self,
        about: impl Fn(&LocalStore, PrincipalId, &scribant_model::Object) -> Result<bool>
        + Send
        + 'static,
        once: bool,
    ) -> Result<u32> {
        let unread: Vec<String> = self
            .handle
            .call(move |shared| {
                let user = shared.record()?.user;
                let mut found = Vec::new();
                for n in crate::live::notifications(shared)? {
                    if n.read || (once && shared.seen_marked().contains(&n.id)) {
                        continue;
                    }
                    let Ok(on) = n.object.parse::<ObjectId>() else {
                        continue;
                    };
                    let passes = shared.with_store(|s| match s.object(on)? {
                        Some(object) => about(s, user, &object),
                        None => Ok(false),
                    })?;
                    if passes {
                        if once {
                            shared.seen_marked().insert(n.id.clone());
                        }
                        found.push(n.id);
                    }
                }
                Ok(found)
            })
            .await?;
        for id in &unread {
            self.mark_notification(id, true).await?;
        }
        Ok(u32::try_from(unread.len()).unwrap_or(u32::MAX))
    }

    /// Clears a notification: the user has dealt with it.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the device does not hold it; or as
    /// [`Account::clear_annotation`].
    pub async fn clear_notification(&self, id: &str) -> Result<()> {
        let held = self.notification(id).await?;
        self.clear_annotation(
            &held.object.to_string(),
            builtin::notification().as_str(),
            &held.key,
            None,
        )
        .await
    }

    /// The level the user set on a container itself: `everything`, `mentions` or `nothing`,
    /// or `None` if it takes its level from the container above it (`mentions` at the top).
    ///
    /// # Errors
    /// If `container` is not an id, the store cannot be read, or the account is gone.
    pub async fn notification_level(&self, container: &str) -> Result<Option<String>> {
        let container = parse_object(container)?;
        self.handle
            .call(move |shared| level_of(shared, container))
            .await
    }

    /// Sets the level on a container, or with `None` lets it follow the container above.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for a level that is not one of the three; or as
    /// [`Account::annotate`]. The server refuses a level on something that is not a container.
    pub async fn set_notification_level(&self, container: &str, level: Option<&str>) -> Result<()> {
        let kind = builtin::notification_level();
        match level {
            Some(level) if LEVELS.contains(&level) => {
                self.annotate(container, kind.as_str(), "", json!({ "level": level }))
                    .await
            }
            Some(level) => Err(ClientError::NotAllowed(format!(
                "{level:?} is not a level: everything, mentions or nothing"
            ))),
            None => {
                self.clear_annotation(container, kind.as_str(), "", None)
                    .await
            }
        }
    }

    /// The user's notification settings in the org.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn notification_settings(&self) -> Result<NotificationSettingsView> {
        self.handle.call(|shared| settings_view(shared)).await
    }

    /// Sets the user's notification settings in the org. Other devices' mutes are kept.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] before the directory has arrived; or as
    /// [`Account::annotate`]. The server refuses an unknown time zone, a time that is not
    /// `HH:MM`, and quiet hours with one end only.
    pub async fn set_notification_settings(
        &self,
        settings: NotificationSettingsView,
    ) -> Result<()> {
        let (root, current, device) = self
            .handle
            .call(|shared| {
                let device = shared.record()?.device.to_string();
                let (root, value) = settings_value(shared)?.ok_or_else(|| {
                    ClientError::NotAllowed("the directory has not arrived yet".into())
                })?;
                Ok((root, value, device))
            })
            .await?;
        let mut devices: Vec<String> = current
            .get("muted_devices")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .filter(|d| *d != device)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if settings.this_device_muted {
            devices.push(device);
        }
        let mut value = Map::new();
        for (field, given) in [
            ("quiet_from", settings.quiet_from),
            ("quiet_to", settings.quiet_to),
            ("time_zone", settings.time_zone),
        ] {
            if let Some(given) = given {
                value.insert(field.into(), json!(given));
            }
        }
        if !devices.is_empty() {
            value.insert("muted_devices".into(), json!(devices));
        }
        self.annotate(
            &root.to_string(),
            builtin::notification_settings().as_str(),
            "",
            Value::Object(value),
        )
        .await
    }
}

/// Whether the user has seen `object`, which a notification of theirs is about (decision 0145):
/// a conversation's own message at or before their read mark, mail they have read or wrote, or
/// something no longer live. A reply is read in its thread (0088), and the rest when opened.
fn seen(store: &LocalStore, user: PrincipalId, object: &scribant_model::Object) -> Result<bool> {
    // The server refuses a mark on what is not live; such notifications are not shown at all.
    if object.state != scribant_model::State::Live {
        return Ok(false);
    }
    let kind = &object.type_ref.name;
    if *kind == builtin::chat_message() {
        let Some(conversation) = object
            .parent
            .map(|p| store.object(p))
            .transpose()?
            .flatten()
        else {
            return Ok(false);
        };
        let name = &conversation.type_ref.name;
        if *name != builtin::chat_channel() && *name != builtin::chat_direct() {
            return Ok(false);
        }
        return Ok(!store.read_floor(&conversation, user, &[])?.below(object.id));
    }
    if *kind == builtin::mail_item() {
        return Ok(object.created_by == user
            || store
                .annotations(object.id)?
                .iter()
                .any(|a| a.kind.as_str() == crate::mail::READ_KIND && a.holder == Some(user)));
    }
    Ok(false)
}
