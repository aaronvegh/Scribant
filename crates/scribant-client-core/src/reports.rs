//! Tickets tied to issues on this device (spec 8.3 and 8.11, decision 0106).
//!
//! A ticket names the issues it reports; each issue holds a `coldline.mail.report` for each
//! ticket, which Scribant keeps. A ticket shows the issues the device holds, with their status
//! and how many customers wait on them; an issue shows its reports, with the customer and the
//! conversation where the device holds the mail. What the user cannot view is left out.

use std::collections::BTreeSet;

use scribant_model::{Annotation, ObjectId, builtin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::error::Result;
use crate::store::LocalStore;

/// An issue a ticket reports, as the ticket shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TicketIssue {
    /// The issue's id.
    pub id: String,
    /// Its key, such as `BUG-142`; empty until the device holds the issue.
    pub key: String,
    /// Its title.
    pub title: String,
    /// `triage`, `open`, `progress`, `fixed` or `wontfix`.
    pub status: String,
    /// How many customers wait on it: its tickets that are not solved.
    #[ts(type = "number")]
    pub waiting: u64,
    /// Whether the user's link to it, or unlink, is not final yet.
    pub pending: bool,
}

impl TicketIssue {
    /// One the ticket names, before the device's copy of it is read.
    pub(crate) fn named(id: String) -> Self {
        Self {
            id,
            key: String::new(),
            title: String::new(),
            status: String::new(),
            waiting: 0,
            pending: false,
        }
    }
}

/// A ticket that reports an issue, as the issue shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueReport {
    /// The ticket's number, such as `SUPPORT-318`.
    pub ticket: String,
    /// `new`, `open`, `waiting` (on the customer) or `solved`.
    pub status: String,
    /// The support mailbox.
    pub mailbox: String,
    /// The conversation, by its first item, if the device holds it.
    pub conversation: Option<String>,
    /// The customer who wrote it, if the device holds the mail.
    pub customer: Option<String>,
}

/// The reports among `annotations`.
fn reports(annotations: &[Annotation]) -> impl Iterator<Item = &Annotation> {
    let kind = builtin::mail_report();
    annotations.iter().filter(move |a| a.kind == kind)
}

fn text(value: &Value, field: &str) -> Option<String> {
    value.get(field).and_then(Value::as_str).map(str::to_owned)
}

/// How many customers the reports among `annotations` say wait: each conversation once, while
/// its ticket is not solved.
fn waiting(annotations: &[Annotation]) -> u64 {
    let open: BTreeSet<String> = reports(annotations)
        .filter(|a| text(&a.value, "status").as_deref() != Some("solved"))
        .filter_map(|a| text(&a.value, "item"))
        .collect();
    u64::try_from(open.len()).unwrap_or(u64::MAX)
}

impl LocalStore {
    /// The issue `id` as a ticket shows it; none if the device does not hold it.
    pub(crate) fn ticket_issue(&self, id: &str) -> Result<Option<TicketIssue>> {
        let Ok(object) = id.parse::<ObjectId>() else {
            return Ok(None);
        };
        let Some(issue) = self
            .object(object)?
            .filter(|o| o.type_ref.name == builtin::issue())
        else {
            return Ok(None);
        };
        let list = match issue.parent {
            Some(parent) => self.object(parent)?,
            None => None,
        };
        let prefix = list
            .as_ref()
            .and_then(|l| text(&l.body, "key"))
            .unwrap_or_default();
        let key = match issue.body.get("number").and_then(Value::as_u64) {
            Some(n) => format!("{prefix}-{n}"),
            None => prefix,
        };
        Ok(Some(TicketIssue {
            id: id.to_owned(),
            key,
            title: text(&issue.body, "title").unwrap_or_default(),
            status: issue
                .lifecycle_state
                .clone()
                .unwrap_or_else(|| "triage".to_owned()),
            waiting: waiting(&self.annotations(object)?),
            pending: false,
        }))
    }

    /// The tickets that report `issue`, in the order of their numbers, and how many customers
    /// wait on it.
    pub(crate) fn issue_reports(&self, issue: ObjectId) -> Result<(Vec<IssueReport>, u64)> {
        let annotations = self.annotations(issue)?;
        let mut shown = Vec::new();
        for a in reports(&annotations) {
            let Some(ticket) = text(&a.value, "ticket") else {
                continue;
            };
            let first = text(&a.value, "item")
                .and_then(|id| id.parse::<ObjectId>().ok())
                .map(|id| self.object(id))
                .transpose()?
                .flatten();
            shown.push(IssueReport {
                ticket,
                status: text(&a.value, "status").unwrap_or_else(|| "open".to_owned()),
                mailbox: text(&a.value, "mailbox").unwrap_or_default(),
                conversation: first.as_ref().map(|o| o.id.to_string()),
                customer: first.as_ref().and_then(|o| text(&o.body, "from")),
            });
        }
        shown.sort_by(|a, b| {
            let number = |r: &IssueReport| {
                r.ticket
                    .rsplit_once('-')
                    .and_then(|(_, n)| n.parse::<u64>().ok())
                    .unwrap_or(0)
            };
            (a.mailbox.as_str(), number(a)).cmp(&(b.mailbox.as_str(), number(b)))
        });
        Ok((shown, waiting(&annotations)))
    }
}

/// The most issues [`crate::client::Account::find_issues`] gives.
const MOST_FOUND: usize = 20;

impl LocalStore {
    /// The issues the device holds whose key or title has `text` in it, for a ticket to link
    /// to: those not done with first, then the newest.
    pub(crate) fn find_issues(&self, text: &str) -> Result<Vec<TicketIssue>> {
        let wanted = text.trim().to_lowercase();
        let mut issues = self.objects_of_type(builtin::issue().as_str())?;
        issues.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        let mut found = Vec::new();
        for object in issues {
            let Some(issue) = self.ticket_issue(&object.id.to_string())? else {
                continue;
            };
            if wanted.is_empty()
                || issue.key.to_lowercase().contains(&wanted)
                || issue.title.to_lowercase().contains(&wanted)
            {
                found.push(issue);
            }
        }
        found.sort_by_key(|i| matches!(i.status.as_str(), "fixed" | "wontfix"));
        found.truncate(MOST_FOUND);
        Ok(found)
    }
}

impl crate::client::Account {
    /// The issues the device holds whose key or title has `text` in it, at most 20, for a
    /// ticket to link to (decision 0106): those not done with first, then the newest.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub async fn find_issues(&self, text: &str) -> Result<Vec<TicketIssue>> {
        let text = text.to_owned();
        self.handle
            .call(move |shared| shared.with_store(|s| s.find_issues(&text)))
            .await
    }
}
