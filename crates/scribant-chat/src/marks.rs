//! What the user marks for themselves (spec 8.1, 8.2): the conversations they star, how far
//! they have read each one, and the messages they save. Each is their own annotation, which
//! nobody else sees and which follows them to every device.

use scribant_sdk::{Error, Object, ObjectId, Result, Sdk, Value, json};
use time::format_description::well_known::Rfc3339;

use crate::names::{CHANNEL, DIRECT, MESSAGE, READ, SAVED, STARRED};
use scribant_sdk::input;

/// A channel or direct conversation the user can see.
async fn conversation(sdk: &Sdk, id: ObjectId) -> Result<Object> {
    let object = sdk.objects().get(id).await?;
    match object.type_ref.name.as_str() {
        CHANNEL | DIRECT => Ok(object),
        _ => Err(Error::Refused("not a conversation".into())),
    }
}

/// `conversation.star`, `conversation.unstar`: keeps a conversation at the top of the user's
/// list, or no longer.
pub(crate) async fn star(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let conversation = conversation(sdk, input::id(input, "conversation")?).await?;
    let kind = crate::name(STARRED)?;
    if on {
        sdk.annotations()
            .set(conversation.id, &kind, "", json!({}))
            .await?;
    } else {
        sdk.annotations()
            .clear(conversation.id, &kind, "", None)
            .await?;
    }
    Ok(json!({ "conversation": conversation.id }))
}

/// `conversation.read`: the user has read a conversation through one of its messages. Any of
/// its messages may be given, so that an earlier one marks the rest unread.
pub(crate) async fn read(sdk: &Sdk, input: &Value) -> Result<Value> {
    let conversation = conversation(sdk, input::id(input, "conversation")?).await?;
    let through = sdk.objects().get(input::id(input, "through")?).await?;
    if through.type_ref.name.as_str() != MESSAGE || through.parent != Some(conversation.id) {
        return Err(Error::Refused(
            "`through` is a message in the conversation".into(),
        ));
    }
    let at = sdk
        .context()
        .now
        .format(&Rfc3339)
        .map_err(|_| Error::Failed)?;
    let kind = crate::name(READ)?;
    let kept = sdk
        .annotations()
        .set(
            conversation.id,
            &kind,
            "",
            json!({ "through": through.id, "at": at }),
        )
        .await?;
    Ok(json!({ "read": kept }))
}

/// `message.save`, `message.unsave`: keeps a message in the user's saved list, or no longer.
pub(crate) async fn save(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let message = sdk.objects().get(input::id(input, "message")?).await?;
    if message.type_ref.name.as_str() != MESSAGE {
        return Err(Error::Refused("only a message is saved".into()));
    }
    let kind = crate::name(SAVED)?;
    if on {
        sdk.annotations()
            .set(message.id, &kind, "", json!({}))
            .await?;
    } else {
        sdk.annotations().clear(message.id, &kind, "", None).await?;
    }
    Ok(json!({ "message": message.id }))
}
