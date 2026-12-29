//! What the user sets up for their mail (spec 8.3, decision 0067): signatures, templates,
//! filing rules, out-of-office and forwarding. Each is their own annotation on the Mail
//! container, which nobody else sees.

use scribant_sdk::input;
use scribant_sdk::{Error, Map, Result, Sdk, Value, json};

use crate::marks::{Tag, has};
use crate::names::{AWAY, FORWARDING, RULE, SIGNATURE, TEMPLATE};

/// The most people and groups mail is forwarded to.
const MAX_FORWARD: usize = 10;

/// Sets the user's annotation of `kind` on the Mail container.
pub(crate) async fn keep(sdk: &Sdk, kind: &str, key: &str, value: Value) -> Result<Value> {
    let container = sdk.messaging().mail_container().await?;
    let kept = sdk
        .annotations()
        .set(container.id, &crate::name(kind)?, key, value)
        .await?;
    Ok(json!({ "kept": kept }))
}

/// Clears the user's annotation of `kind` on the Mail container.
pub(crate) async fn drop_kept(sdk: &Sdk, kind: &str, key: &str) -> Result<Value> {
    let container = sdk.messaging().mail_container().await?;
    let cleared = sdk
        .annotations()
        .clear(container.id, &crate::name(kind)?, key, None)
        .await?;
    Ok(json!({ "cleared": cleared.is_some() }))
}

/// The mailbox in `field`, which the user must be in.
async fn own_mailbox(sdk: &Sdk, input: &Value, field: &str) -> Result<scribant_sdk::Mailbox> {
    let mailbox = crate::mailboxes::find(sdk, input::id(input, field)?, field).await?;
    if sdk
        .directory()
        .is_member(sdk.context().user, mailbox.audience)
        .await?
    {
        Ok(mailbox)
    } else {
        Err(Error::Denied {
            action: "use this mailbox".into(),
        })
    }
}

/// `signature.save`, `signature.clear`: the user's signature in one of their mailboxes.
pub(crate) async fn signature(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let mailbox = own_mailbox(sdk, input, "mailbox").await?;
    let key = mailbox.id.to_string();
    if on {
        let body = input::value(input, "body")?;
        keep(sdk, SIGNATURE, &key, json!({ "body": body })).await
    } else {
        drop_kept(sdk, SIGNATURE, &key).await
    }
}

/// `template.save`, `template.delete`: one of the user's templates, by an id they chose.
pub(crate) async fn template(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let key = input::id(input, "id")?.to_string();
    if !on {
        return drop_kept(sdk, TEMPLATE, &key).await;
    }
    let mut value = Map::new();
    value.insert("name".into(), json!(input::text(input, "name")?.trim()));
    for field in ["subject", "body"] {
        if let Some(given) = input.get(field).filter(|v| !v.is_null()) {
            value.insert(field.into(), given.clone());
        }
    }
    keep(sdk, TEMPLATE, &key, Value::Object(value)).await
}

/// `rule.save`, `rule.delete`: one of the user's filing rules, by an id they chose. A rule has
/// at least one condition and one action; its folder and label are the user's own.
pub(crate) async fn rule(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let key = input::id(input, "id")?.to_string();
    if !on {
        return drop_kept(sdk, RULE, &key).await;
    }
    let mut value = Map::new();
    // Senders may be people, groups or outside addresses, as mail comes from them.
    let (from, _) = crate::send::addressed(sdk, input, "from").await?;
    if !from.is_empty() {
        value.insert("from".into(), json!(from));
    }
    if let Some(subject) = input::optional_text(input, "subject")?.map(str::trim)
        && !subject.is_empty()
    {
        value.insert("subject".into(), json!(subject));
    }
    if input::optional_id(input, "mailbox")?.is_some() {
        let mailbox = own_mailbox(sdk, input, "mailbox").await?;
        value.insert("mailbox".into(), json!(mailbox.id));
    }
    if value.is_empty() {
        return Err(Error::Refused(
            "a rule needs a condition: `from`, `subject` or `mailbox`".into(),
        ));
    }
    let mut acts = false;
    if let Some(folder) = input::optional_text(input, "folder")? {
        // A rule may file in the Archive, the Trash or a folder of the user's; never out of sight.
        if folder != "archive"
            && folder != crate::marks::TRASH
            && !has(sdk, Tag::Folder, folder).await?
        {
            return Err(Error::Refused("`folder` is not one of yours".into()));
        }
        value.insert("folder".into(), json!(folder));
        acts = true;
    }
    if let Some(label) = input::optional_text(input, "label")? {
        if !has(sdk, Tag::Label, label).await? {
            return Err(Error::Refused("`label` is not one of yours".into()));
        }
        value.insert("label".into(), json!(label));
        acts = true;
    }
    for flag in ["star", "read"] {
        if input::optional_bool(input, flag)? == Some(true) {
            value.insert(flag.into(), json!(true));
            acts = true;
        }
    }
    if !acts {
        return Err(Error::Refused(
            "a rule needs an action: `folder`, `label`, `star` or `read`".into(),
        ));
    }
    keep(sdk, RULE, &key, Value::Object(value)).await
}

/// `away.set`, `away.clear`: the user's out-of-office reply, between two times.
pub(crate) async fn away(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    if !on {
        return drop_kept(sdk, AWAY, "").await;
    }
    let starts = input::optional_time(input, "starts")?.ok_or_else(|| input::bad("starts"))?;
    let ends = input::optional_time(input, "ends")?.ok_or_else(|| input::bad("ends"))?;
    if ends <= starts || ends <= sdk.context().now {
        return Err(Error::Refused(
            "`ends` is after `starts`, and in the future".into(),
        ));
    }
    let mut value = json!({
        "starts": input["starts"],
        "ends": input["ends"],
        "subject": input::text(input, "subject")?.trim(),
    });
    if let Some(body) = input.get("body").filter(|v| !v.is_null()) {
        value["body"] = body.clone();
    }
    keep(sdk, AWAY, "", value).await
}

/// `forwarding.set`, `forwarding.clear`: where the user's mail is sent on to.
pub(crate) async fn forwarding(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    if !on {
        return drop_kept(sdk, FORWARDING, "").await;
    }
    // People, groups, mailboxes, or outside addresses (decision 0099).
    let (mut to, outside) = crate::send::addressed(sdk, input, "to").await?;
    to.sort();
    to.dedup();
    if to.is_empty() || to.len() > MAX_FORWARD {
        return Err(Error::Refused(format!(
            "mail is forwarded to 1 to {MAX_FORWARD} people, groups or addresses"
        )));
    }
    if outside {
        let own = sdk.messaging().mailbox(sdk.context().user).await?;
        if sdk.messaging().outside_address(own.id).await?.is_none() {
            return Err(Error::Refused(
                "mail is forwarded outside only from a mailbox with an external address".into(),
            ));
        }
    }
    keep(sdk, FORWARDING, "", json!({ "to": to })).await
}
