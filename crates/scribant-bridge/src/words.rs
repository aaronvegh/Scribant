//! What a person types in the app, as the rich text the core keeps, and back again to go on
//! editing. An `@` before the name of someone in the directory is a mention of them
//! (decision 0063).

use scribant_client_core::Account;
use scribant_formats::markdown::{self, Mentionable};
use serde_json::Value;

use crate::protocol::Failure;

/// The people and groups the account's user can mention: those its directory holds.
async fn mentionable(account: &Account) -> Result<Vec<Mentionable>, Failure> {
    let Some(directory) = account.directory().await? else {
        return Ok(Vec::new());
    };
    let people = directory
        .people
        .iter()
        .filter(|person| person.active)
        .map(|person| (&person.id, &person.name, false));
    let groups = directory
        .groups
        .iter()
        .map(|group| (&group.id, &group.name, true));
    Ok(people
        .chain(groups)
        .filter_map(|(id, name, group)| {
            Some(Mentionable {
                id: id.parse().ok()?,
                name: name.clone(),
                group,
            })
        })
        .collect())
}

/// Typed words as rich text, with their mentions.
pub(crate) async fn read(account: &Account, text: &str) -> Result<Value, Failure> {
    let people = mentionable(account).await?;
    markdown::typed_to_rich_text(text, &people)
        .map_err(|error| Failure::not_allowed(error.to_string()))
}

/// What is said with files: its words as rich text, or for files alone an empty paragraph,
/// as the other apps send them. Words or files there must be.
pub(crate) async fn read_with_files(
    account: &Account,
    text: &str,
    files: &[String],
) -> Result<Value, Failure> {
    match read_if_any(account, Some(text)).await? {
        Some(body) => Ok(body),
        None if files.is_empty() => Err(Failure::not_allowed("the message is empty")),
        None => Ok(no_words()),
    }
}

/// A body with no words: an empty paragraph.
pub(crate) fn no_words() -> Value {
    serde_json::json!({ "type": "doc", "content": [{ "type": "paragraph" }] })
}

/// Typed words as rich text; none for no words.
pub(crate) async fn read_if_any(
    account: &Account,
    text: Option<&str>,
) -> Result<Option<Value>, Failure> {
    match text {
        Some(text) if !text.trim().is_empty() => read(account, text).await.map(Some),
        _ => Ok(None),
    }
}
