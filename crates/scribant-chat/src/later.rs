//! What the user keeps for later (spec 8.2, decision 0056): drafts that follow them across
//! their devices, messages scheduled to send, and reminders on messages.
//!
//! A draft is the user's own annotation on a conversation, or on a message for a reply in its
//! thread. With `send_at`, it is a scheduled message: when that time comes, the platform calls
//! [`due`], which posts it as the message `send_id` that the client chose, so that posting it
//! twice posts it once, and clears the draft. If it can no longer be posted, the draft stays,
//! unscheduled, and the user is told. A reminder is the user's own annotation on a message:
//! when its time comes, the user is reminded of the message and the reminder is cleared.

use scribant_sdk::{Due, Error, ObjectId, Remind, Result, Sdk, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::messages;
use crate::names::{DRAFT, MESSAGE, REMINDER};
use scribant_sdk::input;

/// How far ahead a message may be scheduled or a reminder set.
const FURTHEST: time::Duration = time::Duration::days(366);

/// A time from the input, at most [`FURTHEST`] ahead. One already past is kept: it falls due at
/// once, as when a device that was offline catches up.
fn when(sdk: &Sdk, input: &Value, field: &str) -> Result<String> {
    let text = input::text(input, field)?;
    let at = OffsetDateTime::parse(text, &Rfc3339)
        .map_err(|_| Error::Refused(format!("`{field}` is not a date and time")))?;
    if at > sdk.context().now + FURTHEST {
        return Err(Error::Refused(format!(
            "`{field}` is at most a year from now"
        )));
    }
    Ok(text.to_owned())
}

/// `draft.save`: keeps the user's draft in a conversation, or in a thread when `on` is a
/// message. With `send_at` and `send_id`, schedules it to be posted then, as that message,
/// after checking the user may post it there now.
pub(crate) async fn save(sdk: &Sdk, input: &Value) -> Result<Value> {
    let on = input::id(input, "on")?;
    let body = input::value(input, "body")?;
    let place = messages::thread_place(sdk, on).await?;
    let mut draft = json!({ "body": body });
    if let Some(files) = input::optional_ids(input, "attachments")?
        && !files.is_empty()
    {
        draft["attachments"] = json!(files);
    }
    if input.get("send_at").is_some_and(|v| !v.is_null()) {
        let send_at = when(sdk, input, "send_at")?;
        let send_id = input::id(input, "send_id")?;
        messages::may_post(sdk, &place, body).await?;
        draft["send_at"] = json!(send_at);
        draft["send_id"] = json!(send_id);
    }
    let kind = crate::name(DRAFT)?;
    let kept = sdk.annotations().set(on, &kind, "", draft).await?;
    Ok(json!({ "draft": kept }))
}

/// `draft.clear`: drops the user's draft in a conversation or thread, and any message it
/// would have sent.
pub(crate) async fn clear(sdk: &Sdk, input: &Value) -> Result<Value> {
    let on = input::id(input, "on")?;
    let kind = crate::name(DRAFT)?;
    let cleared = sdk.annotations().clear(on, &kind, "", None).await?;
    Ok(json!({ "cleared": cleared.is_some() }))
}

/// `reminder.set`: reminds the user of a message at `at`.
pub(crate) async fn remind(sdk: &Sdk, input: &Value) -> Result<Value> {
    let message = input::id(input, "message")?;
    let at = when(sdk, input, "at")?;
    let object = sdk.objects().get(message).await?;
    if object.type_ref.name.as_str() != MESSAGE {
        return Err(Error::Refused("a reminder goes on a message".into()));
    }
    let kind = crate::name(REMINDER)?;
    let kept = sdk
        .annotations()
        .set(message, &kind, "", json!({ "at": at }))
        .await?;
    Ok(json!({ "reminder": kept }))
}

/// `reminder.clear`: the user no longer wants reminding of a message.
pub(crate) async fn forget(sdk: &Sdk, input: &Value) -> Result<Value> {
    let message = input::id(input, "message")?;
    let kind = crate::name(REMINDER)?;
    let cleared = sdk.annotations().clear(message, &kind, "", None).await?;
    Ok(json!({ "cleared": cleared.is_some() }))
}

/// A draft or reminder whose time has come, acting for its holder.
pub(crate) async fn due(sdk: &Sdk, due: &Due) -> Result<()> {
    let annotation = &due.annotation;
    match annotation.kind.as_str() {
        REMINDER => {
            sdk.notifications()
                .remind(annotation.object, Remind::Reminder)
                .await?;
            let kind = crate::name(REMINDER)?;
            // A message gone, or out of the user's sight, takes its reminder with it.
            match sdk
                .annotations()
                .clear(annotation.object, &kind, "", None)
                .await
            {
                Ok(_) | Err(Error::NotFound) => Ok(()),
                Err(error) => Err(error),
            }
        }
        DRAFT => send(sdk, annotation.object, &annotation.value).await,
        _ => Ok(()),
    }
}

/// Posts a scheduled draft, then clears it. If it cannot be posted, it stays as an
/// unscheduled draft and the user is told; a failure of the server is tried again later.
async fn send(sdk: &Sdk, on: ObjectId, draft: &Value) -> Result<()> {
    let (Some(body), Some(send_id)) = (draft.get("body"), draft.get("send_id")) else {
        return Ok(());
    };
    let mut input = json!({ "id": send_id, "conversation": on.to_string(), "body": body });
    let files = draft.get("attachments").cloned();
    if let Some(files) = &files {
        input["attachments"] = files.clone();
    }
    let kind = crate::name(DRAFT)?;
    match messages::post(sdk, &input).await {
        Ok(_) => {
            sdk.annotations().clear(on, &kind, "", None).await?;
            Ok(())
        }
        Err(Error::Failed) => Err(Error::Failed),
        Err(error) => {
            tracing::info!(%error, "a scheduled message could not be posted");
            // Kept as a draft, so nothing the user wrote is lost. If the place is gone or
            // closed to them, they are told of nothing, and the draft goes with it.
            let mut kept = json!({ "body": body });
            if let Some(files) = files {
                kept["attachments"] = files;
            }
            match sdk.annotations().set(on, &kind, "", kept).await {
                Ok(_) => {
                    sdk.notifications().remind(on, Remind::NotSent).await?;
                    Ok(())
                }
                Err(Error::Failed) => Err(Error::Failed),
                Err(_) => Ok(()),
            }
        }
    }
}
