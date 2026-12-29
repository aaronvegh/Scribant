//! What mail asks of its recipients, and who handles it (spec 8.3, decision 0066): approvals,
//! decided once by a recipient and recorded in the audit log, and claims on items in role
//! mailboxes, held by one member of the mailbox's group at a time.

use scribant_sdk::input;
use scribant_sdk::{Annotation, Error, Mailbox, Object, PrincipalId, Result, Sdk, Value, json};

use crate::names::{APPROVAL, CLAIM};

/// The principals in an item's addressing fields, as the user sees them: the Bcc shows only
/// what is theirs (decision 0030).
fn addressed(item: &Object) -> Vec<PrincipalId> {
    ["to", "cc", "bcc"]
        .iter()
        .filter_map(|f| item.body.get(*f).and_then(Value::as_array))
        .flatten()
        .filter_map(|p| p.as_str()?.parse().ok())
        .collect()
}

/// Whether the user is among an item's recipients: in a principal its To, Cc or Bcc names.
async fn is_recipient(sdk: &Sdk, item: &Object) -> Result<bool> {
    let user = sdk.context().user;
    for principal in addressed(item) {
        if principal == user || sdk.directory().is_member(user, principal).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `mail.approve`, `mail.decline`: a recipient's decision on an item that asks for approval.
/// It is final, and the store records it in the audit log.
pub(crate) async fn decide(sdk: &Sdk, input: &Value, approve: bool) -> Result<Value> {
    let item = crate::item(sdk, input, "item").await?;
    if item.body.get("approval") != Some(&json!(true)) {
        return Err(Error::Refused("this mail does not ask for approval".into()));
    }
    let user = sdk.context().user;
    if item.created_by == user || !is_recipient(sdk, &item).await? {
        return Err(Error::Denied {
            action: "decide on this mail".into(),
        });
    }
    let kind = crate::name(APPROVAL)?;
    if sdk
        .annotations()
        .on(item.id)
        .await?
        .iter()
        .any(|a| a.kind == kind && a.holder == Some(user))
    {
        return Err(Error::Refused("you have already decided".into()));
    }
    let decision = if approve { "approved" } else { "declined" };
    let kept = sdk
        .annotations()
        .set(item.id, &kind, "", json!({ "decision": decision }))
        .await?;
    tracing::info!(item = %item.id, decision, "approval decided");
    Ok(json!({ "approval": kept }))
}

/// The item and role mailbox a claim is about, checking the user may claim there: the
/// mailbox is a role mailbox, its group holds the user, and the item is addressed to it. In a
/// ticket, the claim is on the conversation's first item, which holds the ticket, whichever
/// item is named: its holder is the ticket's assignee (decision 0103).
async fn claimable(sdk: &Sdk, input: &Value) -> Result<(Object, Mailbox)> {
    let named = crate::item(sdk, input, "item").await?;
    let mailbox = crate::mailboxes::find(sdk, input::id(input, "mailbox")?, "mailbox").await?;
    if mailbox.user.is_some() {
        return Err(Error::Refused(
            "only mail in a role mailbox is claimed".into(),
        ));
    }
    if !sdk
        .directory()
        .is_member(sdk.context().user, mailbox.audience)
        .await?
    {
        return Err(Error::Denied {
            action: "claim mail in this mailbox".into(),
        });
    }
    let root = crate::tickets::root(sdk, &named).await?;
    if crate::tickets::ticket(sdk, &root, mailbox.id)
        .await?
        .is_some()
    {
        return Ok((root, mailbox));
    }
    if !addressed(&named).contains(&mailbox.audience) {
        return Err(Error::Refused("this mail is not in that mailbox".into()));
    }
    Ok((named, mailbox))
}

/// The claims on an item in a mailbox that count, oldest first: those whose holders are still
/// in the mailbox's audience (decision 0066). A claim's id is a `UUIDv7` made when it was first
/// set, and marking it done keeps it, so the order is the order of claiming.
async fn claims(sdk: &Sdk, item: &Object, mailbox: &Mailbox) -> Result<Vec<Annotation>> {
    let kind = crate::name(CLAIM)?;
    let key = mailbox.id.to_string();
    let mut found = Vec::new();
    for claim in sdk.annotations().on(item.id).await? {
        if claim.kind != kind || claim.key != key {
            continue;
        }
        let Some(holder) = claim.holder else { continue };
        if sdk.directory().is_member(holder, mailbox.audience).await? {
            found.push(claim);
        }
    }
    found.sort_by_key(|c| c.id);
    Ok(found)
}

/// `mail.claim`: the user claims an item in a role mailbox, to handle it. When two claim at
/// once, the earlier claim stands and the later is withdrawn.
pub(crate) async fn claim(sdk: &Sdk, input: &Value) -> Result<Value> {
    let (item, mailbox) = claimable(sdk, input).await?;
    let user = sdk.context().user;
    let taken = |claims: &[Annotation]| claims.first().filter(|c| c.holder != Some(user)).cloned();
    let before = claims(sdk, &item, &mailbox).await?;
    if let Some(mine) = before.iter().find(|c| c.holder == Some(user)) {
        return Ok(json!({ "claim": mine }));
    }
    if taken(&before).is_some() {
        return Err(Error::Refused("someone has already claimed this".into()));
    }
    let kind = crate::name(CLAIM)?;
    let key = mailbox.id.to_string();
    let mine = sdk
        .annotations()
        .set(item.id, &kind, &key, json!({ "done": false }))
        .await?;
    // Read back: another member may have claimed it at the same moment.
    if taken(&claims(sdk, &item, &mailbox).await?).is_some() {
        sdk.annotations().clear(item.id, &kind, &key, None).await?;
        return Err(Error::Refused("someone has already claimed this".into()));
    }
    Ok(json!({ "claim": mine }))
}

/// `mail.release`: the user lets go of their claim.
pub(crate) async fn release(sdk: &Sdk, input: &Value) -> Result<Value> {
    let (item, mailbox) = claimable(sdk, input).await?;
    sdk.annotations()
        .clear(item.id, &crate::name(CLAIM)?, &mailbox.id.to_string(), None)
        .await?;
    Ok(json!({ "item": item.id }))
}

/// `mail.done`: the user marks the item they claimed done, or not done.
pub(crate) async fn done(sdk: &Sdk, input: &Value) -> Result<Value> {
    let (item, mailbox) = claimable(sdk, input).await?;
    let done = input::optional_bool(input, "done")?.unwrap_or(true);
    let user = sdk.context().user;
    if !claims(sdk, &item, &mailbox)
        .await?
        .iter()
        .any(|c| c.holder == Some(user))
    {
        return Err(Error::Refused("claim it first".into()));
    }
    let kept = sdk
        .annotations()
        .set(
            item.id,
            &crate::name(CLAIM)?,
            &mailbox.id.to_string(),
            json!({ "done": done }),
        )
        .await?;
    Ok(json!({ "claim": kept }))
}
