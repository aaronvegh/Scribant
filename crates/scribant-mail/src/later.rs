//! Drafts and scheduled sending (spec 8.3, decision 0067), and what the platform calls Mail for
//! when an annotation falls due: a scheduled draft, or mail that reached someone who asked to
//! be acted for.
//!
//! A draft is the user's own annotation on the Mail container, keyed by the id the item will
//! have when it is sent, so sending it twice sends it once. With `send_at` it is scheduled:
//! when that time comes, Mail sends it as the user and clears the draft. If it can no longer be
//! sent, the draft stays, unscheduled, and the user is told.

use scribant_sdk::input;
use scribant_sdk::{Due, Error, Map, ObjectId, Remind, Result, Sdk, Value, json};

use crate::names::{DELIVERY, DRAFT};

/// How far ahead mail may be scheduled.
const FURTHEST: time::Duration = time::Duration::days(366);

/// The fields of an item a draft keeps, as `mail.send` takes them.
const FIELDS: [&str; 13] = [
    "from",
    "subject",
    "body",
    "attachments",
    "to",
    "cc",
    "bcc",
    "reply_to",
    "forwarded",
    "importance",
    "respond_by",
    "approval",
    "note",
];

/// `draft.save`: keeps the user's draft, by the id it will be sent as. With `send_at`,
/// schedules it, after checking it could be sent now.
pub(crate) async fn save(sdk: &Sdk, input: &Value) -> Result<Value> {
    let id = input::id(input, "id")?;
    let mut draft = Map::new();
    for field in FIELDS {
        if let Some(value) = input.get(field).filter(|v| !v.is_null()) {
            draft.insert(field.into(), value.clone());
        }
    }
    // An outside address is kept as its contact, as the item will name it (spec 4.8).
    crate::send::address_contacts(sdk, &mut draft).await?;
    if let Some(at) = input::optional_time(input, "send_at")? {
        if at > sdk.context().now + FURTHEST {
            return Err(Error::Refused(
                "`send_at` is at most a year from now".into(),
            ));
        }
        let mut as_sent = Value::Object(draft.clone());
        as_sent["id"] = json!(id);
        crate::send::prepare(sdk, &as_sent).await?;
        draft.insert("send_at".into(), input["send_at"].clone());
    }
    let container = sdk.messaging().mail_container().await?;
    let kept = sdk
        .annotations()
        .set(
            container.id,
            &crate::name(DRAFT)?,
            &id.to_string(),
            Value::Object(draft),
        )
        .await?;
    Ok(json!({ "draft": kept }))
}

/// `draft.clear`: drops the user's draft, and anything it would have sent.
pub(crate) async fn clear(sdk: &Sdk, input: &Value) -> Result<Value> {
    let id = input::id(input, "id")?;
    let cleared = forget_draft(sdk, id).await?;
    Ok(json!({ "cleared": cleared }))
}

/// Clears the user's draft `id`, if there is one.
pub(crate) async fn forget_draft(sdk: &Sdk, id: ObjectId) -> Result<bool> {
    let container = sdk.messaging().mail_container().await?;
    let cleared = sdk
        .annotations()
        .clear(container.id, &crate::name(DRAFT)?, &id.to_string(), None)
        .await?;
    Ok(cleared.is_some())
}

/// An annotation of Mail's whose time has come, acting for its holder.
pub(crate) async fn due(sdk: &Sdk, due: &Due) -> Result<()> {
    let annotation = &due.annotation;
    match annotation.kind.as_str() {
        DRAFT => send(sdk, annotation.object, &annotation.key, &annotation.value).await,
        DELIVERY => crate::delivery::deliver(sdk, annotation.object).await,
        _ => Ok(()),
    }
}

/// Sends a scheduled draft, then clears it. If it cannot be sent, it stays as an unscheduled
/// draft and the user is told; a failure of the server is tried again later.
async fn send(sdk: &Sdk, container: ObjectId, key: &str, draft: &Value) -> Result<()> {
    let mut input = draft.clone();
    input["id"] = json!(key);
    match crate::send::send_as(sdk, &input, None).await {
        Ok(_) => {
            sdk.annotations()
                .clear(container, &crate::name(DRAFT)?, key, None)
                .await?;
            Ok(())
        }
        Err(Error::Failed) => Err(Error::Failed),
        Err(error) => {
            tracing::info!(%error, "scheduled mail could not be sent");
            // Kept as a draft, unscheduled, so nothing the user wrote is lost.
            let mut kept = draft.clone();
            if let Some(map) = kept.as_object_mut() {
                map.remove("send_at");
            }
            sdk.annotations()
                .set(container, &crate::name(DRAFT)?, key, kept)
                .await?;
            sdk.notifications().remind(container, Remind::NotSent).await
        }
    }
}
