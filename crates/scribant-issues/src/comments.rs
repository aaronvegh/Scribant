//! Comments on issues (decision 0104). Posting one needs `comment` on the issue; the people it
//! mentions are told, as in Chat.

use scribant_sdk::{Error, Map, NewObject, Object, Result, Sdk, Value, input, json};

use crate::issues::issue;
use crate::lists::of_type;
use crate::names::COMMENT;

/// A comment, refusing anything else.
async fn comment(sdk: &Sdk, input: &Value) -> Result<Object> {
    of_type(sdk, input::id(input, "comment")?, COMMENT, "a comment").await
}

/// The files given, or none: a null clears them (decision 0076).
fn attachments(input: &Value) -> Result<Option<Value>> {
    Ok(input::optional_ids(input, "attachments")?.map(|files| {
        if files.is_empty() {
            Value::Null
        } else {
            json!(files)
        }
    }))
}

/// `comment.post`: comments on an issue.
pub(crate) async fn post(sdk: &Sdk, input: &Value) -> Result<Value> {
    let issue = issue(sdk, input::id(input, "issue")?).await?;
    let mut body = Map::new();
    body.insert("body".into(), input::value(input, "body")?.clone());
    if let Some(files) = attachments(input)?
        && !files.is_null()
    {
        body.insert("attachments".into(), files);
    }
    let mut new = NewObject::new(crate::name(COMMENT)?, issue.id, Value::Object(body));
    new.id = input::optional_id(input, "id")?;
    let comment = sdk.objects().create(new).await?;
    Ok(json!({ "comment": comment }))
}

/// `comment.edit`: changes the author's own comment.
pub(crate) async fn edit(sdk: &Sdk, input: &Value) -> Result<Value> {
    let comment = comment(sdk, input).await?;
    if comment.created_by != sdk.context().user {
        return Err(Error::Denied {
            action: "edit".into(),
        });
    }
    let mut patch = Map::new();
    patch.insert("body".into(), input::value(input, "body")?.clone());
    if let Some(files) = attachments(input)? {
        patch.insert("attachments".into(), files);
    }
    let edited = sdk
        .objects()
        .update(comment.id, input::base(input)?, patch)
        .await?;
    Ok(json!({ "comment": edited }))
}

/// `comment.delete`: moves a comment to the trash. For its author, or for someone with
/// `manage` on it, who moderates.
pub(crate) async fn delete(sdk: &Sdk, input: &Value) -> Result<Value> {
    let comment = comment(sdk, input).await?;
    if comment.created_by != sdk.context().user
        && !sdk.objects().verbs(comment.id).await?.contains("manage")
    {
        return Err(Error::Denied {
            action: "manage".into(),
        });
    }
    let trashed = sdk.objects().trash(comment.id, input::base(input)?).await?;
    Ok(json!({ "comment": trashed }))
}
