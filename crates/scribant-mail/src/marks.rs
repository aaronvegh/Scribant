//! What the user marks for themselves (spec 8.1, 8.3, decision 0066): read state, stars, where
//! they filed an item in each mailbox, labels, and their own folders and labels. Each is their
//! own annotation, which nobody else sees and which follows them to every device. Reading also
//! records a receipt for the sender.

use scribant_sdk::input;
use scribant_sdk::{Error, ObjectId, Result, Sdk, Value, json};

use crate::names::{FILED, FLAG, FOLDER, LABEL, LABELLED, READ};

/// The folders every mailbox has besides the user's own. The Inbox is no annotation at all.
const INBOX: &str = "inbox";
const ARCHIVE: &str = "archive";
/// What the user deleted: kept until they empty the Trash (decision 0080).
pub(crate) const TRASH: &str = "trash";
/// What the user emptied from the Trash, which no list shows them again. Mail is never recalled
/// (decision 0066): the sender and the other recipients keep their copies.
const DELETED: &str = "deleted";

/// Whether `folder` is one every mailbox has, which needs no folder of the user's.
pub(crate) fn built_in(folder: &str) -> bool {
    [ARCHIVE, TRASH, DELETED].contains(&folder)
}

/// The most characters in a folder's or label's name.
const MAX_NAME_CHARS: usize = 100;

/// `mail.read`, `mail.unread`: the user has opened the item, or wants it unread again. The
/// first opening is recorded for the sender, and is not taken back.
pub(crate) async fn read(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let item = crate::item(sdk, input, "item").await?;
    let kind = crate::name(READ)?;
    if on {
        sdk.annotations()
            .set(item.id, &kind, "", json!({ "at": crate::now(sdk)? }))
            .await?;
        sdk.messaging().receipt(item.id).await?;
    } else {
        sdk.annotations().clear(item.id, &kind, "", None).await?;
    }
    Ok(json!({ "item": item.id }))
}

/// `mail.flag`, `mail.unflag`: stars the item for the user, or no longer.
pub(crate) async fn flag(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let item = crate::item(sdk, input, "item").await?;
    let kind = crate::name(FLAG)?;
    if on {
        sdk.annotations().set(item.id, &kind, "", json!({})).await?;
    } else {
        sdk.annotations().clear(item.id, &kind, "", None).await?;
    }
    Ok(json!({ "item": item.id }))
}

/// A folder or a label: the user's own, kept on the Mail container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tag {
    Folder,
    Label,
}

impl Tag {
    const fn kind(self) -> &'static str {
        match self {
            Self::Folder => FOLDER,
            Self::Label => LABEL,
        }
    }
}

/// Whether the user has a folder or label with this id.
pub(crate) async fn has(sdk: &Sdk, which: Tag, id: &str) -> Result<bool> {
    let user = sdk.context().user;
    let container = sdk.messaging().mail_container().await?;
    Ok(sdk
        .annotations()
        .on(container.id)
        .await?
        .iter()
        .any(|a| a.kind.as_str() == which.kind() && a.holder == Some(user) && a.key == id))
}

/// `folder.save`, `label.save`: makes one of the user's folders or labels, with an id the
/// client chose, or renames it.
pub(crate) async fn save_box(sdk: &Sdk, input: &Value, which: Tag) -> Result<Value> {
    let id = input::id(input, "id")?;
    let name = input::text(input, "name")?.trim();
    let chars = name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS {
        return Err(Error::Refused(format!(
            "a name has 1 to {MAX_NAME_CHARS} characters"
        )));
    }
    let container = sdk.messaging().mail_container().await?;
    let kept = sdk
        .annotations()
        .set(
            container.id,
            &crate::name(which.kind())?,
            &id.to_string(),
            json!({ "name": name }),
        )
        .await?;
    Ok(json!({ "saved": kept }))
}

/// `folder.delete`, `label.delete`: deletes one of the user's folders or labels. Items filed in
/// a deleted folder are shown in the Archive; a deleted label is no longer shown (decision
/// 0066).
pub(crate) async fn delete_box(sdk: &Sdk, input: &Value, which: Tag) -> Result<Value> {
    let id = input::id(input, "id")?;
    let container = sdk.messaging().mail_container().await?;
    sdk.annotations()
        .clear(
            container.id,
            &crate::name(which.kind())?,
            &id.to_string(),
            None,
        )
        .await?;
    Ok(json!({ "deleted": id }))
}

/// `mail.file`: files the item in one of the user's mailboxes: in the Inbox (or Sent, where
/// they sent it), the Archive, the Trash, one of their folders, or out of sight once deleted
/// from the Trash.
pub(crate) async fn file(sdk: &Sdk, input: &Value) -> Result<Value> {
    let item = crate::item(sdk, input, "item").await?;
    let mailbox: ObjectId = input::id(input, "mailbox")?;
    crate::mailboxes::find(sdk, mailbox, "mailbox").await?;
    let folder = input::text(input, "folder")?;
    let kind = crate::name(FILED)?;
    let key = mailbox.to_string();
    if folder == INBOX {
        sdk.annotations().clear(item.id, &kind, &key, None).await?;
    } else {
        if !built_in(folder) && !has(sdk, Tag::Folder, folder).await? {
            return Err(Error::Refused("`folder` is not one of yours".into()));
        }
        sdk.annotations()
            .set(item.id, &kind, &key, json!({ "folder": folder }))
            .await?;
    }
    Ok(json!({ "item": item.id, "mailbox": mailbox, "folder": folder }))
}

/// `mail.label`, `mail.unlabel`: puts one of the user's labels on the item, or takes it off.
pub(crate) async fn label(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let item = crate::item(sdk, input, "item").await?;
    let label = input::id(input, "label")?.to_string();
    let kind = crate::name(LABELLED)?;
    if on {
        if !has(sdk, Tag::Label, &label).await? {
            return Err(Error::Refused("`label` is not one of yours".into()));
        }
        sdk.annotations()
            .set(item.id, &kind, &label, json!({}))
            .await?;
    } else {
        sdk.annotations()
            .clear(item.id, &kind, &label, None)
            .await?;
    }
    Ok(json!({ "item": item.id, "label": label }))
}
