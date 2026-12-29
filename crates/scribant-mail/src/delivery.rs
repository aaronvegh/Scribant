//! Acting for the person mail reached (decision 0067): when the store marks a new item for
//! someone who set up rules, out-of-office or forwarding, the platform calls Mail as them.
//!
//! Their rules run first, in the order they were made, and the mark is cleared once they have:
//! a failure before then is tried again. Out-of-office and forwarding send mail, so they run
//! after the mark is gone, and at most once: a failure is logged, never repeated.

use scribant_sdk::{
    Annotation, Error, Mailbox, Object, ObjectId, PrincipalId, Result, Sdk, Value, json,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::names::{ANSWERED, AWAY, DELIVERY, FILED, FLAG, FORWARDING, LABELLED, READ, RULE};

/// The principals in some of an item's addressing fields.
fn named(item: &Object, fields: &[&str]) -> Vec<PrincipalId> {
    fields
        .iter()
        .filter_map(|f| item.body.get(*f).and_then(Value::as_array))
        .flatten()
        .filter_map(|p| p.as_str()?.parse().ok())
        .collect()
}

fn principal(item: &Object, field: &str) -> Option<PrincipalId> {
    item.body.get(field)?.as_str()?.parse().ok()
}

fn time_of(value: &Value, field: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value.get(field)?.as_str()?, &Rfc3339).ok()
}

/// What the person set up, read from their annotations on the Mail container.
struct Setup {
    rules: Vec<Annotation>,
    away: Option<Annotation>,
    forwarding: Option<Annotation>,
    answered: Vec<Annotation>,
}

async fn setup(sdk: &Sdk, container: ObjectId) -> Result<Setup> {
    let user = sdk.context().user;
    let mut setup = Setup {
        rules: Vec::new(),
        away: None,
        forwarding: None,
        answered: Vec::new(),
    };
    for a in sdk.annotations().on(container).await? {
        if a.holder != Some(user) {
            continue;
        }
        match a.kind.as_str() {
            RULE => setup.rules.push(a),
            AWAY => setup.away = Some(a),
            FORWARDING => setup.forwarding = Some(a),
            ANSWERED => setup.answered.push(a),
            _ => {}
        }
    }
    // Rule ids are `UUIDv7`s the client chose, so key order is the order they were made.
    setup.rules.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(setup)
}

/// The person's mailboxes the item reached, by the fields they appear in.
async fn reached(sdk: &Sdk, item: &Object, fields: &[&str]) -> Result<Vec<Mailbox>> {
    let user = sdk.context().user;
    let addressed = named(item, fields);
    let mut found = Vec::new();
    for mailbox in sdk.messaging().mailboxes().await? {
        if addressed.contains(&mailbox.audience)
            && sdk.directory().is_member(user, mailbox.audience).await?
        {
            found.push(mailbox);
        }
    }
    Ok(found)
}

/// Whether a rule's conditions all hold for an item that reached `mailboxes`.
fn matches(rule: &Value, item: &Object, mailboxes: &[Mailbox]) -> bool {
    if let Some(from) = rule.get("from").and_then(Value::as_array) {
        let senders = [principal(item, "from"), Some(item.created_by)];
        let named = from
            .iter()
            .filter_map(|p| p.as_str()?.parse::<PrincipalId>().ok())
            .any(|p| senders.contains(&Some(p)));
        if !named {
            return false;
        }
    }
    if let Some(text) = rule.get("subject").and_then(Value::as_str) {
        let subject = item
            .body
            .get("subject")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_lowercase();
        if !subject.contains(&text.to_lowercase()) {
            return false;
        }
    }
    if let Some(mailbox) = rule.get("mailbox").and_then(Value::as_str)
        && !mailboxes.iter().any(|m| m.id.to_string() == mailbox)
    {
        return false;
    }
    true
}

/// Runs the person's rules on the item.
async fn file(sdk: &Sdk, item: &Object, setup: &Setup) -> Result<()> {
    let mailboxes = reached(sdk, item, &["to", "cc", "bcc"]).await?;
    for rule in &setup.rules {
        let rule = &rule.value;
        if !matches(rule, item, &mailboxes) {
            continue;
        }
        let annotations = sdk.annotations();
        if let Some(folder) = rule.get("folder").and_then(Value::as_str) {
            for mailbox in &mailboxes {
                annotations
                    .set(
                        item.id,
                        &crate::name(FILED)?,
                        &mailbox.id.to_string(),
                        json!({ "folder": folder }),
                    )
                    .await?;
            }
        }
        if let Some(label) = rule.get("label").and_then(Value::as_str) {
            annotations
                .set(item.id, &crate::name(LABELLED)?, label, json!({}))
                .await?;
        }
        if rule.get("star") == Some(&json!(true)) {
            annotations
                .set(item.id, &crate::name(FLAG)?, "", json!({}))
                .await?;
        }
        if rule.get("read") == Some(&json!(true)) {
            annotations
                .set(
                    item.id,
                    &crate::name(READ)?,
                    "",
                    json!({ "at": crate::now(sdk)? }),
                )
                .await?;
            sdk.messaging().receipt(item.id).await?;
        }
    }
    Ok(())
}

/// Sends the out-of-office reply, if the person is away, the item came to their own mailbox in
/// To or Cc, and its sender has had no reply this time away.
async fn reply_away(sdk: &Sdk, item: &Object, setup: &Setup, container: ObjectId) -> Result<()> {
    let Some(away) = &setup.away else {
        return Ok(());
    };
    // Mail sent by itself, such as a list's, a bounce or another out-of-office reply, is never
    // answered (RFC 3834, decision 0099).
    if item.body.get("automatic") == Some(&Value::Bool(true)) {
        return Ok(());
    }
    let now = sdk.context().now;
    let (Some(starts), Some(ends)) = (time_of(&away.value, "starts"), time_of(&away.value, "ends"))
    else {
        return Ok(());
    };
    if now < starts || now >= ends {
        return Ok(());
    }
    let user = sdk.context().user;
    let Some(own) = reached(sdk, item, &["to", "cc"])
        .await?
        .into_iter()
        .find(|m| m.user == Some(user))
    else {
        return Ok(());
    };
    let Some(sender) = principal(item, "from") else {
        return Ok(());
    };
    let key = sender.to_string();
    if setup
        .answered
        .iter()
        .any(|a| a.key == key && a.set_at >= away.set_at)
    {
        return Ok(());
    }
    // Recorded first, so a reply goes at most once.
    sdk.annotations()
        .set(
            container,
            &crate::name(ANSWERED)?,
            &key,
            json!({ "at": crate::now(sdk)? }),
        )
        .await?;
    let mut input = json!({
        "id": ObjectId::generate(),
        "from": own.id,
        "to": [sender],
        "subject": away.value["subject"],
        "reply_to": item.id,
    });
    if let Some(body) = away.value.get("body") {
        input["body"] = body.clone();
    }
    crate::send::send_as(sdk, &input, Some("away")).await?;
    Ok(())
}

/// Forwards the item, if it came to the person's own mailbox and they forward their mail.
async fn forward(sdk: &Sdk, item: &Object, setup: &Setup) -> Result<()> {
    let Some(forwarding) = &setup.forwarding else {
        return Ok(());
    };
    let user = sdk.context().user;
    let Some(own) = reached(sdk, item, &["to", "cc", "bcc"])
        .await?
        .into_iter()
        .find(|m| m.user == Some(user))
    else {
        return Ok(());
    };
    let mut input = json!({
        "id": ObjectId::generate(),
        "from": own.id,
        "to": forwarding.value["to"],
        "subject": item.body["subject"],
        "forwarded": item.id,
    });
    // Its words and its files, as a forward carries them (decision 0077).
    if let Some(body) = item.body.get("body") {
        input["body"] = body.clone();
    }
    if let Some(files) = item.body.get("attachments") {
        input["attachments"] = files.clone();
    }
    crate::send::send_as(sdk, &input, Some("forwarded")).await?;
    Ok(())
}

/// Acts for the person the item reached, then clears the mark.
pub(crate) async fn deliver(sdk: &Sdk, item: ObjectId) -> Result<()> {
    let item = match sdk.objects().get(item).await {
        Ok(item) => item,
        // Gone, or out of their sight: there is nothing to act on, and the mark went with it.
        Err(Error::NotFound) => return Ok(()),
        Err(error) => return Err(error),
    };
    let container = sdk.messaging().mail_container().await?;
    let setup = setup(sdk, container.id).await?;
    file(sdk, &item, &setup).await?;
    sdk.annotations()
        .clear(item.id, &crate::name(DELIVERY)?, "", None)
        .await?;
    let user = sdk.context().user;
    // Mail the app sent by itself never sets off more, and nobody answers themselves.
    if item.body.get("auto").is_some_and(|a| !a.is_null()) || item.created_by == user {
        return Ok(());
    }
    if let Err(error) = reply_away(sdk, &item, &setup, container.id).await {
        tracing::warn!(%error, item = %item.id, "an out-of-office reply could not be sent");
    }
    if let Err(error) = forward(sdk, &item, &setup).await {
        tracing::warn!(%error, item = %item.id, "mail could not be forwarded");
    }
    Ok(())
}
