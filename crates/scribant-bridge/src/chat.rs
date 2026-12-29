//! What the app asks of Chat beyond reading and posting: changing, deleting, pinning, saving
//! and being reminded of a message; drafts and sending later; who is typing; starting a direct
//! conversation; and making, joining, changing and leaving channels and spaces (spec 8.2).
//! Chat's search is Search's (`search.rs`).

use scribant_client_core::Client;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// A request of Chat's, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Changes the words of the user's own message. They are as typed: Markdown, in which an
    /// `@` before a name in the directory mentions them. Its files stay as they are.
    EditMessage {
        account: String,
        message: String,
        text: String,
    },
    /// Moves a message to the trash: the user's own, or any if they may manage it.
    DeleteMessage { account: String, message: String },
    /// Starts a direct conversation with some people, the user among them or not: its id,
    /// chosen now, so that the app can show it at once. The app first looks for one it has.
    OpenDirect {
        account: String,
        participants: Vec<String>,
    },
    /// Pins a message to its conversation, or unpins it.
    Pin {
        account: String,
        message: String,
        on: bool,
    },
    /// Saves a message for later, or takes it off the user's saved messages.
    SaveMessage {
        account: String,
        message: String,
        on: bool,
    },
    /// Reminds the user of a message at a time, in RFC 3339; without one, clears the reminder.
    Remind {
        account: String,
        message: String,
        #[serde(default)]
        at: Option<String>,
    },
    /// Keeps the user's draft in a conversation, or of a reply to a message, as typed:
    /// Markdown, as a message is posted. A draft is kept on the server, so it follows the user.
    SaveDraft {
        account: String,
        on: String,
        text: String,
        #[serde(default)]
        attachments: Vec<String>,
    },
    /// Schedules the draft to be posted at a time, in RFC 3339, at most a year ahead: the id
    /// of the message it will be.
    #[serde(rename_all = "camelCase")]
    ScheduleMessage {
        account: String,
        on: String,
        text: String,
        #[serde(default)]
        attachments: Vec<String>,
        send_at: String,
    },
    /// Drops the user's draft, and with it any time it was to be sent.
    ClearDraft { account: String, on: String },
    /// Says the user is typing in a conversation, or has stopped.
    Typing {
        account: String,
        conversation: String,
        on: bool,
    },
    /// Joins a channel, or leaves it. Leaving a private channel gives up the place in it.
    Join {
        account: String,
        channel: String,
        on: bool,
    },
    /// Makes a channel in a space: its id, chosen now, so that the app can show it at once.
    MakeChannel {
        account: String,
        space: String,
        name: String,
        /// `open`, `private` or `announcement`, fixed once it is made.
        kind: String,
        #[serde(default)]
        topic: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
    /// Changes a channel's name, topic, description and whether anyone in it may use
    /// `@channel` and `@here`, from version `base`. A topic or description that is empty is
    /// taken off.
    #[serde(rename_all = "camelCase")]
    ChangeChannel {
        account: String,
        channel: String,
        base: u64,
        name: String,
        topic: String,
        description: String,
        #[serde(default)]
        mention_all: Option<bool>,
    },
    /// Archives a channel, from version `base`, or brings it back.
    ArchiveChannel {
        account: String,
        channel: String,
        base: u64,
        on: bool,
    },
    /// Adds someone or a group to a private channel, or names a poster in an announcement
    /// one; or takes them off.
    ChannelPerson {
        account: String,
        channel: String,
        principal: String,
        on: bool,
    },
    /// Makes a space in the org: open to everyone in it, or only to those added.
    #[serde(rename_all = "camelCase")]
    MakeSpace {
        account: String,
        name: String,
        #[serde(default)]
        description: Option<String>,
        open: bool,
    },
    /// The grants on an object, as the server has them: who is in a private channel, and
    /// who posts in an announcement one.
    Grants { account: String, object: String },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "editMessage"
            | "deleteMessage"
            | "openDirect"
            | "pin"
            | "saveMessage"
            | "remind"
            | "saveDraft"
            | "scheduleMessage"
            | "clearDraft"
            | "typing"
            | "join"
            | "makeChannel"
            | "changeChannel"
            | "archiveChannel"
            | "channelPerson"
            | "makeSpace"
            | "grants"
    )
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    match request {
        Request::EditMessage { .. }
        | Request::DeleteMessage { .. }
        | Request::OpenDirect { .. }
        | Request::Pin { .. }
        | Request::SaveMessage { .. }
        | Request::Remind { .. } => messages(client, request).await,
        Request::SaveDraft { .. }
        | Request::ScheduleMessage { .. }
        | Request::ClearDraft { .. }
        | Request::Typing { .. } => writing(client, request).await,
        Request::ChannelPerson { .. } | Request::MakeSpace { .. } | Request::Grants { .. } => {
            people(client, request).await
        }
        _ => channels(client, request).await,
    }
}

/// Answers a request about messages and what is written.
async fn messages(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::EditMessage {
            account: id,
            message,
            text,
        } => {
            let account = account(&id)?;
            let body = crate::words::read(&account, &text).await?;
            account.edit_message(&message, body, None).await?;
            Ok(Value::Null)
        }
        Request::DeleteMessage {
            account: id,
            message,
        } => {
            account(&id)?.delete_message(&message).await?;
            Ok(Value::Null)
        }
        Request::OpenDirect {
            account: id,
            participants,
        } => {
            if participants.is_empty() {
                return Err(Failure::not_allowed("a conversation is with someone"));
            }
            let conversation = scribant_client_core::chat::new_id();
            account(&id)?
                .act(
                    "coldline.chat",
                    "direct.open",
                    None,
                    json!({ "id": conversation, "participants": participants }),
                )
                .await?;
            Ok(json!(conversation))
        }
        Request::Pin {
            account: id,
            message,
            on,
        } => {
            account(&id)?.pin(&message, on).await?;
            Ok(Value::Null)
        }
        Request::SaveMessage {
            account: id,
            message,
            on,
        } => {
            account(&id)?.save_message(&message, on).await?;
            Ok(Value::Null)
        }
        Request::Remind {
            account: id,
            message,
            at,
        } => {
            account(&id)?.remind(&message, at.as_deref()).await?;
            Ok(Value::Null)
        }
        _ => Err(Failure::not_allowed("not a request about messages")),
    }
}

/// Answers a request about what the user is writing: drafts, sending later and typing.
async fn writing(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::SaveDraft {
            account: id,
            on,
            text,
            attachments,
        } => {
            let account = account(&id)?;
            let body = crate::words::read_with_files(&account, &text, &attachments).await?;
            account.save_draft(&on, body, &attachments).await?;
            Ok(Value::Null)
        }
        Request::ScheduleMessage {
            account: id,
            on,
            text,
            attachments,
            send_at,
        } => {
            let account = account(&id)?;
            let body = crate::words::read_with_files(&account, &text, &attachments).await?;
            let message = account
                .schedule_message(&on, body, &attachments, &send_at)
                .await?;
            Ok(json!(message))
        }
        Request::ClearDraft { account: id, on } => {
            account(&id)?.clear_draft(&on).await?;
            Ok(Value::Null)
        }
        Request::Typing {
            account: id,
            conversation,
            on,
        } => {
            let account = account(&id)?;
            if on {
                account.typing(&conversation).await?;
            } else {
                account.stop_typing(&conversation).await?;
            }
            Ok(Value::Null)
        }
        _ => Err(Failure::not_allowed("not a request about writing")),
    }
}

/// Answers a request about channels and spaces, through Chat's actions (decision 0053), so
/// that Chat's rules hold and each change posts its notice.
async fn channels(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    let optional = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
    let act = async |id: &str, name: &str, channel: &str, input: Value| {
        account(id)?
            .act(scribant_client_core::chat::APP, name, Some(channel), input)
            .await?;
        Ok::<_, Failure>(Value::Null)
    };
    match request {
        Request::Join {
            account: id,
            channel,
            on,
        } => {
            let name = if on { "channel.join" } else { "channel.leave" };
            act(&id, name, &channel, json!({ "channel": channel })).await
        }
        Request::MakeChannel {
            account: id,
            space,
            name,
            kind,
            topic,
            description,
        } => {
            let channel = scribant_client_core::chat::new_id();
            let mut input =
                json!({ "id": channel, "space": space, "name": name.trim(), "kind": kind });
            if let Some(topic) = optional(topic) {
                input["topic"] = json!(topic.trim());
            }
            if let Some(description) = optional(description) {
                input["description"] = json!(description.trim());
            }
            account(&id)?
                .act(
                    scribant_client_core::chat::APP,
                    "channel.create",
                    None,
                    input,
                )
                .await?;
            Ok(json!(channel))
        }
        Request::ChangeChannel {
            account: id,
            channel,
            base,
            name,
            topic,
            description,
            mention_all,
        } => {
            let text = |t: String| optional(Some(t)).map_or(Value::Null, |t| json!(t.trim()));
            let mut input = json!({
                "channel": channel,
                "base": base,
                "name": name.trim(),
                "topic": text(topic),
                "description": text(description),
            });
            if let Some(on) = mention_all {
                input["mention_all"] = json!(on);
            }
            act(&id, "channel.update", &channel, input).await
        }
        Request::ArchiveChannel {
            account: id,
            channel,
            base,
            on,
        } => {
            let name = if on {
                "channel.archive"
            } else {
                "channel.unarchive"
            };
            act(
                &id,
                name,
                &channel,
                json!({ "channel": channel, "base": base }),
            )
            .await
        }
        _ => Err(Failure::not_allowed("not a request about channels")),
    }
}

/// Answers a request about who is in a channel, and making a space.
async fn people(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::ChannelPerson {
            account: id,
            channel,
            principal,
            on,
        } => {
            let name = if on { "channel.add" } else { "channel.remove" };
            let input = json!({ "channel": channel, "principal": principal });
            account(&id)?
                .act(scribant_client_core::chat::APP, name, Some(&channel), input)
                .await?;
            Ok(Value::Null)
        }
        Request::MakeSpace {
            account: id,
            name,
            description,
            open,
        } => {
            let description = description.filter(|d| !d.trim().is_empty());
            let space = account(&id)?
                .create_space(&name, description.as_deref(), !open)
                .await?;
            Ok(json!(space))
        }
        Request::Grants {
            account: id,
            object,
        } => {
            let grants = account(&id)?.grants(&object).await?;
            serde_json::to_value(grants).map_err(|error| Failure::not_allowed(error.to_string()))
        }
        _ => Err(Failure::not_allowed("not a request about people")),
    }
}
