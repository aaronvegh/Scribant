//! Tickets in support mailboxes (spec 8.3, decision 0103).
//!
//! A ticket is a customer's conversation in a role mailbox with support on: a
//! `coldline.mail.ticket` annotation on the conversation's first item, one for each mailbox,
//! keyed by its id. Scribant makes it when the customer's first mail arrives, numbered in the
//! mailbox, and opens it again when the customer writes. Here, the mailbox's people set its
//! status and priority, and link it to the issues it reports (decision 0106); a reply to the
//! customer sets it waiting on them, and the assignee, the one holding its claim, hears of what
//! others change.

use scribant_sdk::input;
use scribant_sdk::{Annotation, Error, Mailbox, Object, ObjectId, Result, Sdk, Value, json};

use crate::names::{CLAIM, TICKET};

/// A ticket's statuses, in the order a ticket usually moves through them.
pub(crate) const STATUSES: [&str; 4] = ["new", "open", "waiting", "solved"];

/// Its priorities, lowest first.
pub(crate) const PRIORITIES: [&str; 4] = ["low", "normal", "high", "urgent"];

/// The type of what a ticket reports.
const ISSUE: &str = "coldline.issues.issue";

/// The most issues one ticket reports.
const MOST_ISSUES: usize = 20;

/// The conversation's first item, which holds its ticket.
pub(crate) async fn root(sdk: &Sdk, item: &Object) -> Result<Object> {
    match item
        .body
        .get("conversation")
        .and_then(Value::as_str)
        .and_then(|id| id.parse::<ObjectId>().ok())
    {
        Some(first) => sdk.objects().get(first).await,
        None => Ok(item.clone()),
    }
}

/// The ticket `root` has in `mailbox`, if it is one.
pub(crate) async fn ticket(sdk: &Sdk, root: &Object, mailbox: ObjectId) -> Result<Option<Value>> {
    let kind = crate::name(TICKET)?;
    let key = mailbox.to_string();
    Ok(sdk
        .annotations()
        .on(root.id)
        .await?
        .into_iter()
        .find(|a| a.kind == kind && a.key == key)
        .map(|a| a.value))
}

/// Who holds the claim on `root` in `mailbox`: the ticket's assignee, while still among the
/// mailbox's people.
async fn assignee(sdk: &Sdk, root: &Object, mailbox: &Mailbox) -> Result<Option<Annotation>> {
    let kind = crate::name(CLAIM)?;
    let key = mailbox.id.to_string();
    let mut claims: Vec<Annotation> = Vec::new();
    for claim in sdk.annotations().on(root.id).await? {
        if claim.kind != kind || claim.key != key {
            continue;
        }
        let Some(holder) = claim.holder else { continue };
        if sdk.directory().is_member(holder, mailbox.audience).await? {
            claims.push(claim);
        }
    }
    claims.sort_by_key(|c| c.id);
    Ok(claims.into_iter().next())
}

/// Tells the ticket's assignee what someone else did to it.
pub(crate) async fn tell_assignee(
    sdk: &Sdk,
    root: &Object,
    mailbox: &Mailbox,
    ticket: &Value,
    what: &str,
) -> Result<()> {
    let Some(holder) = assignee(sdk, root, mailbox).await?.and_then(|c| c.holder) else {
        return Ok(());
    };
    if holder == sdk.context().user {
        return Ok(());
    }
    let subject = root
        .body
        .get("subject")
        .and_then(Value::as_str)
        .unwrap_or("");
    let title: String = format!("{}: {subject}", number(ticket))
        .chars()
        .take(200)
        .collect();
    sdk.notifications()
        .send(root.id, &[holder], title.trim(), Some(what))
        .await
}

/// The ticket's number as people say it: `SUPPORT-318`.
pub(crate) fn number(ticket: &Value) -> String {
    format!(
        "{}-{}",
        ticket
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or("TICKET"),
        ticket.get("number").and_then(Value::as_u64).unwrap_or(0)
    )
}

/// The support mailbox `field` names, which the user is among the people of.
async fn support_mailbox(sdk: &Sdk, input: &Value) -> Result<Mailbox> {
    let mailbox = crate::mailboxes::find(sdk, input::id(input, "mailbox")?, "mailbox").await?;
    if !sdk
        .directory()
        .is_member(sdk.context().user, mailbox.audience)
        .await?
    {
        return Err(Error::Denied {
            action: "change tickets in this mailbox".into(),
        });
    }
    Ok(mailbox)
}

/// `ticket.set`: the mailbox's people set a ticket's status, priority, or both. `item` is any
/// item of the conversation.
pub(crate) async fn set(sdk: &Sdk, input: &Value) -> Result<Value> {
    let item = crate::item(sdk, input, "item").await?;
    let mailbox = support_mailbox(sdk, input).await?;
    let root = root(sdk, &item).await?;
    let Some(mut ticket) = ticket(sdk, &root, mailbox.id).await? else {
        return Err(Error::Refused(
            "this mail is not a ticket in that mailbox".into(),
        ));
    };
    let status = input::optional_text(input, "status")?;
    let priority = input::optional_text(input, "priority")?;
    if status.is_none() && priority.is_none() {
        return Err(Error::Refused("give `status`, `priority`, or both".into()));
    }
    let mut changed = Vec::new();
    if let Some(status) = status {
        if !STATUSES.contains(&status) {
            return Err(Error::Refused(format!("`{status}` is not a ticket status")));
        }
        if ticket.get("status").and_then(Value::as_str) != Some(status) {
            ticket["status"] = json!(status);
            ticket["at"] = json!(crate::now(sdk)?);
            changed.push(format!("Status: {status}"));
        }
    }
    if let Some(priority) = priority {
        if !PRIORITIES.contains(&priority) {
            return Err(Error::Refused(format!("`{priority}` is not a priority")));
        }
        if ticket.get("priority").and_then(Value::as_str) != Some(priority) {
            ticket["priority"] = json!(priority);
            changed.push(format!("Priority: {priority}"));
        }
    }
    if changed.is_empty() {
        return Ok(json!({ "ticket": ticket }));
    }
    let kept = sdk
        .annotations()
        .set(
            root.id,
            &crate::name(TICKET)?,
            &mailbox.id.to_string(),
            ticket,
        )
        .await?;
    tracing::info!(item = %root.id, mailbox = %mailbox.id, "ticket changed");
    tell_assignee(sdk, &root, &mailbox, &kept.value, &changed.join(", ")).await?;
    Ok(json!({ "ticket": kept }))
}

/// `ticket.link` and `ticket.unlink`: the mailbox's people say a ticket reports `issue`, or no
/// longer does. Either needs `view` on the issue, which one the user cannot view is refused as
/// if it did not exist; each issue then holds the ticket's report (decision 0106).
pub(crate) async fn link(sdk: &Sdk, input: &Value, linked: bool) -> Result<Value> {
    let item = crate::item(sdk, input, "item").await?;
    let mailbox = support_mailbox(sdk, input).await?;
    let issue = sdk.objects().get(input::id(input, "issue")?).await?;
    if issue.type_ref.name.as_str() != ISSUE {
        return Err(Error::Refused("a ticket reports issues only".into()));
    }
    let title = issue
        .body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let issue = issue.id;
    let root = root(sdk, &item).await?;
    let Some(mut ticket) = ticket(sdk, &root, mailbox.id).await? else {
        return Err(Error::Refused(
            "this mail is not a ticket in that mailbox".into(),
        ));
    };
    let mut issues: Vec<String> = ticket
        .get("issues")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let id = issue.to_string();
    let had = issues.contains(&id);
    if had == linked {
        return Ok(json!({ "ticket": ticket }));
    }
    if linked {
        if issues.len() >= MOST_ISSUES {
            return Err(Error::Refused(format!(
                "a ticket reports at most {MOST_ISSUES} issues"
            )));
        }
        issues.push(id);
    } else {
        issues.retain(|i| *i != id);
    }
    ticket["issues"] = json!(issues);
    let kept = sdk
        .annotations()
        .set(
            root.id,
            &crate::name(TICKET)?,
            &mailbox.id.to_string(),
            ticket,
        )
        .await?;
    tracing::info!(item = %root.id, mailbox = %mailbox.id, %issue, linked, "ticket's issues changed");
    let what = if linked {
        format!("Reports: {title}")
    } else {
        format!("No longer reports: {title}")
    };
    tell_assignee(sdk, &root, &mailbox, &kept.value, &what).await?;
    Ok(json!({ "ticket": kept }))
}

/// After the mailbox's people replied to the customer in `root`'s conversation: a new or open
/// ticket now waits on the customer. A solved one stays solved.
pub(crate) async fn replied(sdk: &Sdk, root: &Object, mailbox: ObjectId) -> Result<()> {
    let Some(mut ticket) = ticket(sdk, root, mailbox).await? else {
        return Ok(());
    };
    if !matches!(
        ticket.get("status").and_then(Value::as_str),
        Some("new" | "open")
    ) {
        return Ok(());
    }
    ticket["status"] = json!("waiting");
    ticket["at"] = json!(crate::now(sdk)?);
    sdk.annotations()
        .set(root.id, &crate::name(TICKET)?, &mailbox.to_string(), ticket)
        .await?;
    Ok(())
}
