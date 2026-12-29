//! What the app can ask of Issues (spec 8.11, decision 0104). Its navigation, lists and
//! issues are live queries, read and watched like any other; these are what a person does to
//! them. What they type, for a description or a comment, is typed text.

use scribant_client_core::Client;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::protocol::Failure;
use crate::words;

/// A request about an account's issues, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Makes an issue list in a space. Its id.
    CreateIssueList {
        account: String,
        space: String,
        name: String,
        key: String,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        components: Vec<String>,
    },
    /// Changes any of a list's `name`, `key`, `description` and `components`.
    UpdateIssueList {
        account: String,
        list: String,
        changes: Value,
    },
    /// Makes a milestone in a list, due on a day such as `2026-12-04` if it has one. Its id.
    CreateMilestone {
        account: String,
        list: String,
        name: String,
        #[serde(default)]
        due: Option<String>,
    },
    /// Changes any of a milestone's `name`, `due` and `closed`.
    UpdateMilestone {
        account: String,
        milestone: String,
        changes: Value,
    },
    /// Files an issue in a list. `fields` holds its `title`, and any of `text` (its
    /// description, as typed), `severity`, `component`, `milestone`, `assignee` and
    /// `attachments`. Its id, which it has at once.
    FileIssue {
        account: String,
        list: String,
        fields: Map<String, Value>,
    },
    /// Changes any of an issue's fields, named as `fileIssue` names them; null clears one.
    UpdateIssue {
        account: String,
        issue: String,
        changes: Map<String, Value>,
    },
    /// Moves an issue to a status: `triage`, `open`, `progress`, `fixed` or `wontfix`.
    SetIssueStatus {
        account: String,
        issue: String,
        status: String,
    },
    /// Comments on an issue, in typed words, with files. The comment's id.
    PostIssueComment {
        account: String,
        issue: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        attachments: Vec<String>,
    },
    /// Changes the user's own comment, and its files if `attachments` is given.
    EditIssueComment {
        account: String,
        comment: String,
        text: String,
        #[serde(default)]
        attachments: Option<Vec<String>>,
    },
    /// Deletes a comment.
    DeleteIssueComment { account: String, comment: String },
    /// What happened to an issue, from the server: it needs the device to be online.
    IssueHistory { account: String, issue: String },
    /// Discards an issue's filing or change that was refused.
    DiscardIssueChange { account: String, change: String },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "createIssueList"
            | "updateIssueList"
            | "createMilestone"
            | "updateMilestone"
            | "fileIssue"
            | "updateIssue"
            | "setIssueStatus"
            | "postIssueComment"
            | "editIssueComment"
            | "deleteIssueComment"
            | "issueHistory"
            | "discardIssueChange"
    )
}

/// An issue's fields as the core takes them: `text`, typed, becomes its `description`, and
/// no words clear it.
async fn fields(
    account: &scribant_client_core::Account,
    mut fields: Map<String, Value>,
) -> Result<Value, Failure> {
    if let Some(text) = fields.remove("text") {
        let description = words::read_if_any(account, text.as_str()).await?;
        fields.insert("description".into(), description.unwrap_or(Value::Null));
    }
    Ok(Value::Object(fields))
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::CreateIssueList {
            account: id,
            space,
            name,
            key,
            description,
            components,
        } => {
            return Ok(json!(
                account(&id)?
                    .create_issue_list(&space, &name, &key, description, components)
                    .await?
            ));
        }
        Request::UpdateIssueList {
            account: id,
            list,
            changes,
        } => account(&id)?.update_issue_list(&list, &changes).await?,
        Request::CreateMilestone {
            account: id,
            list,
            name,
            due,
        } => {
            return Ok(json!(
                account(&id)?.create_milestone(&list, &name, due).await?
            ));
        }
        Request::UpdateMilestone {
            account: id,
            milestone,
            changes,
        } => account(&id)?.update_milestone(&milestone, &changes).await?,
        other => return about_an_issue(client, other).await,
    }
    Ok(Value::Null)
}

/// Answers a request about one issue.
async fn about_an_issue(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::FileIssue {
            account: id,
            list,
            fields: given,
        } => {
            let account = account(&id)?;
            let fields = fields(&account, given).await?;
            return Ok(json!(account.file_issue(&list, &fields).await?));
        }
        Request::UpdateIssue {
            account: id,
            issue,
            changes,
        } => {
            let account = account(&id)?;
            let changes = fields(&account, changes).await?;
            account.update_issue(&issue, &changes).await?;
        }
        Request::SetIssueStatus {
            account: id,
            issue,
            status,
        } => account(&id)?.set_issue_status(&issue, &status).await?,
        Request::PostIssueComment {
            account: id,
            issue,
            text,
            attachments,
        } => {
            let account = account(&id)?;
            // A comment may be its files alone.
            let body = match words::read_if_any(&account, Some(&text)).await? {
                Some(body) => body,
                None if attachments.is_empty() => {
                    return Err(Failure::not_allowed("the comment is empty"));
                }
                None => words::no_words(),
            };
            return Ok(json!(
                account
                    .post_issue_comment(&issue, body, &attachments)
                    .await?
            ));
        }
        Request::EditIssueComment {
            account: id,
            comment,
            text,
            attachments,
        } => {
            let account = account(&id)?;
            let body = words::read(&account, &text).await?;
            account
                .edit_issue_comment(&comment, body, attachments)
                .await?;
        }
        Request::DeleteIssueComment {
            account: id,
            comment,
        } => account(&id)?.delete_issue_comment(&comment).await?,
        Request::IssueHistory { account: id, issue } => {
            return Ok(json!(account(&id)?.issue_history(&issue).await?));
        }
        Request::DiscardIssueChange {
            account: id,
            change,
        } => account(&id)?.discard(&change).await?,
        Request::CreateIssueList { .. }
        | Request::UpdateIssueList { .. }
        | Request::CreateMilestone { .. }
        | Request::UpdateMilestone { .. } => {
            return Err(Failure::not_allowed("not about an issue"));
        }
    }
    Ok(Value::Null)
}
