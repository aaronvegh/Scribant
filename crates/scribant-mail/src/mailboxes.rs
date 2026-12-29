//! Mailboxes (spec 8.3, decisions 0065 and 0066): the user's own, its delegates, and role
//! mailboxes, which an Owner or Admin makes and changes.

use scribant_sdk::input;
use scribant_sdk::{
    Error, Mailbox, MailboxChange, ObjectId, PrincipalId, Result, Sdk, Value, json,
};

/// A mailbox as an action gives it.
pub(crate) fn shown(mailbox: &Mailbox) -> Value {
    json!({
        "id": mailbox.id,
        "audience": mailbox.audience,
        "user": mailbox.user,
        "group": mailbox.group,
        "address": mailbox.address,
        "name": mailbox.name,
    })
}

/// The mailbox `id`, as the directory lists it.
pub(crate) async fn find(sdk: &Sdk, id: ObjectId, field: &str) -> Result<Mailbox> {
    sdk.messaging()
        .mailboxes()
        .await?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| Error::Refused(format!("`{field}` is not a mailbox")))
}

/// `mailbox.open`: the user's own mailbox, made the first time, and the Mail container.
pub(crate) async fn open(sdk: &Sdk) -> Result<Value> {
    let user = sdk.context().user;
    let mailbox = sdk.messaging().mailbox(user).await?;
    let container = sdk.messaging().mail_container().await?;
    Ok(json!({ "mailbox": shown(&mailbox), "container": container.id }))
}

/// A role mailbox's address and name, as given: the address without any `@`, lower case.
fn address(text: &str) -> String {
    text.trim()
        .trim_start_matches('@')
        .trim_end_matches('@')
        .to_lowercase()
}

/// `mailbox.create`: a role mailbox at `address`, named `name`, read by `group`'s members.
/// The store checks the user is an Owner or Admin, and the address.
pub(crate) async fn create(sdk: &Sdk, input: &Value) -> Result<Value> {
    let at = address(input::text(input, "address")?);
    let name = input::text(input, "name")?.trim();
    let group = input::principal(input, "group")?;
    let made = sdk.messaging().create_mailbox(&at, name, group).await?;
    tracing::info!(mailbox = %made.id, "role mailbox made");
    Ok(json!({ "mailbox": shown(&made) }))
}

/// `mailbox.update`: a role mailbox's address, name or linked group.
pub(crate) async fn update(sdk: &Sdk, input: &Value) -> Result<Value> {
    let mailbox = input::id(input, "mailbox")?;
    let change = MailboxChange {
        address: input::optional_text(input, "address")?.map(address),
        name: input::optional_text(input, "name")?.map(|n| n.trim().to_owned()),
        group: input::optional_principal(input, "group")?,
        support: input::optional_bool(input, "support")?,
        ticket_key: input::optional_text(input, "ticket_key")?.map(|k| k.trim().to_uppercase()),
    };
    let changed = sdk.messaging().update_mailbox(mailbox, change).await?;
    Ok(json!({ "mailbox": changed }))
}

/// A personal mailbox's delegates: its audience's members but its user.
async fn delegates_of(sdk: &Sdk, mailbox: &Mailbox) -> Result<Vec<PrincipalId>> {
    let user = mailbox.user.ok_or(Error::NotFound)?;
    Ok(sdk
        .directory()
        .members(mailbox.audience)
        .await?
        .into_iter()
        .filter(|m| *m != user)
        .collect())
}

/// `delegate.add`, `delegate.remove`: changes the user's delegates. With `mailbox`, a delegate
/// takes themselves off someone else's.
pub(crate) async fn delegate(sdk: &Sdk, input: &Value, adding: bool) -> Result<Value> {
    let user = sdk.context().user;
    let delegate = input::principal(input, "delegate")?;
    let mailbox = match input::optional_id(input, "mailbox")? {
        Some(id) => find(sdk, id, "mailbox").await?,
        None => sdk.messaging().mailbox(user).await?,
    };
    if mailbox.user.is_none() {
        return Err(Error::Refused(
            "only a person's own mailbox has delegates".into(),
        ));
    }
    let mut delegates = delegates_of(sdk, &mailbox).await?;
    if adding {
        if !delegates.contains(&delegate) {
            delegates.push(delegate);
        }
    } else {
        delegates.retain(|d| *d != delegate);
    }
    let now = sdk
        .messaging()
        .set_delegates(mailbox.id, &delegates)
        .await?;
    Ok(json!({ "mailbox": mailbox.id, "delegates": now }))
}
