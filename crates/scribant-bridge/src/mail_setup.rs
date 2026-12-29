//! What the app can ask of Mail beyond reading and writing it (spec 8.3): what a support
//! mailbox's people do to its tickets, what is done with mail held in quarantine, and what a
//! person sets up for their own mail.

use scribant_client_core::Client;
use scribant_client_core::mail::{MailAway, MailRule, MailTagKind};
use scribant_formats::markdown;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// An out-of-office reply as the app writes it: its words typed, not rich text.
#[derive(Debug, Deserialize)]
struct Away {
    /// When it starts, an RFC 3339 time.
    starts: String,
    /// When it ends.
    ends: String,
    subject: String,
    #[serde(default)]
    text: Option<String>,
}

/// A folder or a label.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Tag {
    Folder,
    Label,
}

impl From<Tag> for MailTagKind {
    fn from(tag: Tag) -> Self {
        match tag {
            Tag::Folder => Self::Folder,
            Tag::Label => Self::Label,
        }
    }
}

/// A request about an account's mail, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Sets a ticket's status, its priority, or both. `conversation` is its first item.
    SetMailTicket {
        account: String,
        conversation: String,
        mailbox: String,
        #[serde(default)]
        status: Option<String>,
        #[serde(default)]
        priority: Option<String>,
    },
    /// Says a ticket reports an issue, or no longer does.
    LinkMailIssue {
        account: String,
        conversation: String,
        mailbox: String,
        issue: String,
        linked: bool,
    },
    /// The issues the device holds whose key or title has `text` in it, for a ticket to link.
    FindMailIssues { account: String, text: String },
    /// Lets mail held in quarantine through, for everyone it reached.
    ReleaseHeldMail { account: String, item: String },
    /// Deletes mail held in quarantine, for everyone it reached.
    DeleteHeldMail { account: String, item: String },
    /// Makes one of the user's folders or labels, or renames it. Its id.
    SaveMailTag {
        account: String,
        kind: Tag,
        #[serde(default)]
        tag: Option<String>,
        name: String,
    },
    /// Deletes one of the user's folders or labels.
    DeleteMailTag {
        account: String,
        kind: Tag,
        tag: String,
    },
    /// Adds a delegate to the user's own mailbox, or removes one.
    SetMailDelegate {
        account: String,
        mailbox: String,
        delegate: String,
        on: bool,
    },
    /// Sets the user's signature in a mailbox, as typed; with no words, clears it.
    SetMailSignature {
        account: String,
        mailbox: String,
        #[serde(default)]
        text: Option<String>,
    },
    /// Makes one of the user's templates, or changes it. Its id.
    SaveMailTemplate {
        account: String,
        #[serde(default)]
        template: Option<String>,
        name: String,
        #[serde(default)]
        subject: Option<String>,
        #[serde(default)]
        text: Option<String>,
    },
    /// Deletes one of the user's templates.
    DeleteMailTemplate { account: String, template: String },
    /// Makes one of the user's filing rules, or changes it. Its id.
    SaveMailRule { account: String, rule: MailRule },
    /// Deletes one of the user's filing rules.
    DeleteMailRule { account: String, rule: String },
    /// Sets the user's out-of-office reply; with none, ends it.
    SetMailAway {
        account: String,
        #[serde(default)]
        away: Option<Away>,
    },
    /// Sets who the user's mail is forwarded to; nobody stops it.
    SetMailForwarding { account: String, to: Vec<String> },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "setMailTicket"
            | "linkMailIssue"
            | "findMailIssues"
            | "releaseHeldMail"
            | "deleteHeldMail"
            | "saveMailTag"
            | "deleteMailTag"
            | "setMailDelegate"
            | "setMailSignature"
            | "saveMailTemplate"
            | "deleteMailTemplate"
            | "saveMailRule"
            | "deleteMailRule"
            | "setMailAway"
            | "setMailForwarding"
    )
}

/// Words typed in the app as rich text; none for no words.
fn typed(text: Option<String>) -> Result<Option<Value>, Failure> {
    match text {
        Some(text) if !text.trim().is_empty() => markdown::typed_to_rich_text(&text, &[])
            .map(Some)
            .map_err(|error| Failure::not_allowed(error.to_string())),
        _ => Ok(None),
    }
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::SetMailTicket {
            account: id,
            conversation,
            mailbox,
            status,
            priority,
        } => {
            account(&id)?
                .set_ticket(
                    &conversation,
                    &mailbox,
                    status.as_deref(),
                    priority.as_deref(),
                )
                .await?;
        }
        Request::LinkMailIssue {
            account: id,
            conversation,
            mailbox,
            issue,
            linked,
        } => {
            account(&id)?
                .link_ticket_issue(&conversation, &mailbox, &issue, linked)
                .await?;
        }
        Request::FindMailIssues { account: id, text } => {
            return Ok(json!(account(&id)?.find_issues(&text).await?));
        }
        Request::ReleaseHeldMail { account: id, item } => {
            account(&id)?.release_held_mail(&item).await?;
        }
        Request::DeleteHeldMail { account: id, item } => {
            account(&id)?.delete_held_mail(&item).await?;
        }
        other => return set_up(client, other).await,
    }
    Ok(Value::Null)
}

/// Answers a request about what a person sets up for their own mail.
async fn set_up(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::SaveMailTag {
            account: id,
            kind,
            tag,
            name,
        } => {
            return Ok(json!(
                account(&id)?
                    .save_mail_tag(kind.into(), tag.as_deref(), &name)
                    .await?
            ));
        }
        Request::DeleteMailTag {
            account: id,
            kind,
            tag,
        } => account(&id)?.delete_mail_tag(kind.into(), &tag).await?,
        Request::SetMailDelegate {
            account: id,
            mailbox,
            delegate,
            on,
        } => {
            account(&id)?
                .set_mail_delegate(&mailbox, &delegate, on)
                .await?;
        }
        Request::SetMailSignature {
            account: id,
            mailbox,
            text,
        } => {
            account(&id)?
                .set_mail_signature(&mailbox, typed(text)?)
                .await?;
        }
        Request::SaveMailTemplate {
            account: id,
            template,
            name,
            subject,
            text,
        } => {
            return Ok(json!(
                account(&id)?
                    .save_mail_template(
                        template.as_deref(),
                        &name,
                        subject.as_deref(),
                        typed(text)?
                    )
                    .await?
            ));
        }
        Request::DeleteMailTemplate {
            account: id,
            template,
        } => account(&id)?.delete_mail_template(&template).await?,
        Request::SaveMailRule { account: id, rule } => {
            return Ok(json!(account(&id)?.save_mail_rule(&rule).await?));
        }
        Request::DeleteMailRule { account: id, rule } => {
            account(&id)?.delete_mail_rule(&rule).await?;
        }
        Request::SetMailAway { account: id, away } => {
            let away = match away {
                Some(away) => Some(MailAway {
                    starts: away.starts,
                    ends: away.ends,
                    subject: away.subject,
                    body: typed(away.text)?,
                }),
                None => None,
            };
            account(&id)?.set_mail_away(away.as_ref()).await?;
        }
        Request::SetMailForwarding { account: id, to } => {
            account(&id)?.set_mail_forwarding(&to).await?;
        }
        Request::SetMailTicket { .. }
        | Request::LinkMailIssue { .. }
        | Request::FindMailIssues { .. }
        | Request::ReleaseHeldMail { .. }
        | Request::DeleteHeldMail { .. } => {
            return Err(Failure::not_allowed("not something a person sets up"));
        }
    }
    Ok(Value::Null)
}
