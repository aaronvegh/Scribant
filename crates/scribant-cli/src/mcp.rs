//! `scribant mcp`: a Model Context Protocol server over stdio, on the CLI's enrolled device, so
//! that Claude, or any MCP client, takes part in Chat, Mail and Issues as the member the device
//! belongs to (spec 8.7, decisions 0025, 0063, 0070 and 0104). Mail's tools are in [`mail`], and
//! Issues' in [`issues`].
//!
//! It is a client like the Mac app: what it reads comes from the device's own synced store,
//! what it writes goes through the outbox, and the server checks every change against the
//! member's grants. It has no access of its own.
//!
//! Messages are written and read as Markdown, with `@Name` mentions (decision 0063). A tool
//! that changes something waits until the server has answered, so a refusal comes back as the
//! tool's error, and a read after it sees the change.
//!
//! Standard output carries only the protocol: nothing else is printed to it.

use std::fmt::Write as _;

use std::collections::BTreeMap;
use std::time::Duration;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::JsonSchema;
use rmcp::{ServerHandler, ServiceExt as _, tool, tool_handler, tool_router};
use scribant_client_core::Account;
use scribant_client_core::chat::{ConversationView, MessageView, ThreadView};
use scribant_client_core::conversations::{ConversationEntry, ConversationList};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::markdown::{self, Mentionable};
use scribant_client_core::view::{
    ConnectionView, DirectoryView, OutboxEntryView, OutboxStatus, SearchQueryView,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::device::{self, Device, DeviceArgs};

mod issues;
mod mail;

/// How long a tool waits for the device to be live, or for the server to answer a change.
const PATIENCE: Duration = Duration::from_secs(30);

/// How many messages a read shows when it is not told, and at most.
const DEFAULT_MESSAGES: usize = 30;
const MAX_MESSAGES: usize = 200;

/// Chat's app id, for the actions the client core has no method for.
const CHAT: &str = "coldline.chat";

/// What a tool says when it fails: the words the client shows the model.
type Outcome = Result<String, String>;

/// Runs the server until the client closes standard input.
pub(crate) async fn serve(args: &DeviceArgs) -> anyhow::Result<()> {
    let device = Device::open(args)?;
    let account = device.account().await?;
    tracing::info!("serving MCP on stdio");
    let service = ChatTools::new(account)
        .serve(rmcp::transport::stdio())
        .await?;
    service.waiting().await?;
    drop(device);
    Ok(())
}

/// The tools, on one account.
#[derive(Clone)]
struct ChatTools {
    account: Account,
    tool_router: ToolRouter<Self>,
}

/// Names and mentions, from the directory.
struct People {
    names: BTreeMap<String, String>,
    mentionable: Vec<Mentionable>,
    me: String,
    org: String,
}

impl People {
    fn name(&self, id: &str) -> String {
        self.names
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("someone ({id})"))
    }

    fn of(directory: &DirectoryView, me: &str) -> Self {
        let mut names = BTreeMap::new();
        let mut mentionable = Vec::new();
        for person in &directory.people {
            names.insert(person.id.clone(), person.name.clone());
            if person.active
                && let Ok(id) = person.id.parse()
            {
                mentionable.push(Mentionable {
                    id,
                    name: person.name.clone(),
                    group: false,
                });
            }
        }
        for group in &directory.groups {
            names.insert(group.id.clone(), group.name.clone());
            if let Ok(id) = group.id.parse() {
                mentionable.push(Mentionable {
                    id,
                    name: group.name.clone(),
                    group: true,
                });
            }
        }
        Self {
            names,
            mentionable,
            me: me.to_owned(),
            org: directory.org_name.clone(),
        }
    }
}

// --- Tool inputs ---

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct ReadConversation {
    /// The conversation: a channel as `#name`, or a conversation's id from
    /// `list_conversations`.
    conversation: String,
    /// How many messages to show, newest last; 30 when not given, at most 200.
    limit: Option<usize>,
    /// Show only messages older than this message id, to page back.
    before: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct ReadThread {
    /// The id of the message that started the thread.
    message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Post {
    /// The conversation: a channel as `#name`, or a conversation's id.
    conversation: String,
    /// The message, in Markdown. Mention someone with `@` and their name as the directory
    /// shows it, or `@channel` and `@here`.
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Reply {
    /// The id of the message to reply to; a reply goes in that message's thread.
    message: String,
    /// The reply, in Markdown, with `@Name` mentions.
    text: String,
    /// Also show the reply in the conversation itself.
    #[serde(default)]
    also_in_channel: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct DirectMessage {
    /// The people to write to, by name as the directory shows it.
    people: Vec<String>,
    /// The message, in Markdown, with `@Name` mentions.
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Edit {
    /// The id of one of your own messages.
    message: String,
    /// Its new text, in Markdown, with `@Name` mentions.
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct MessageRef {
    /// The message's id.
    message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct React {
    /// The message's id.
    message: String,
    /// The emoji, such as 👍.
    emoji: String,
    /// Take the reaction away instead of adding it.
    #[serde(default)]
    remove: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct MarkRead {
    /// The conversation: a channel as `#name`, or a conversation's id.
    conversation: String,
    /// The message to mark it read through; its newest message when not given.
    through: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Notifications {
    /// Show read notifications too, not only unread ones.
    #[serde(default)]
    all: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct NotificationRefs {
    /// The notifications' ids, from `notifications`.
    ids: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Channel {
    /// The channel, as `#name` or its id.
    channel: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Search {
    /// The words to find.
    text: String,
    /// Search only in this conversation: a channel as `#name`, or its id.
    conversation: Option<String>,
}

// --- Tools ---

#[tool_router]
impl ChatTools {
    fn new(account: Account) -> Self {
        Self {
            account,
            tool_router: Self::tool_router() + Self::mail_router() + Self::issues_router(),
        }
    }

    #[tool(
        description = "Your Chat conversations: the channels you joined, by space, and your direct conversations, with unread counts and mentions. Also the channels you could join. Each shows its id, which the other tools take."
    )]
    async fn list_conversations(&self) -> Outcome {
        let people = self.ready().await?;
        let list = self.conversations().await?;
        let mut out = format!("You are {} in {}.\n", people.name(&people.me), people.org);
        if !list.starred.is_empty() {
            out.push_str("\n## Starred\n");
            for entry in &list.starred {
                out.push_str(&entry_line(entry, &people));
            }
        }
        for space in &list.spaces {
            let _ = writeln!(out, "\n## {}", space.name);
            for entry in &space.channels {
                out.push_str(&entry_line(entry, &people));
            }
        }
        if !list.direct.is_empty() {
            out.push_str("\n## Direct conversations\n");
            for entry in &list.direct {
                out.push_str(&entry_line(entry, &people));
            }
        }
        if !list.others.is_empty() {
            out.push_str("\n## Channels you could join\n");
            for entry in &list.others {
                out.push_str(&entry_line(entry, &people));
            }
        }
        Ok(out)
    }

    #[tool(
        description = "Reads a conversation's messages, oldest first, in Markdown: each with its id, author and time, and its thread's reply count. Use `before` with the oldest id shown to read further back."
    )]
    async fn read_conversation(&self, Parameters(input): Parameters<ReadConversation>) -> Outcome {
        let people = self.ready().await?;
        let entry = self.conversation(&input.conversation).await?;
        let limit = input
            .limit
            .unwrap_or(DEFAULT_MESSAGES)
            .clamp(1, MAX_MESSAGES);
        let before = input.before.as_deref();
        let mut view = self.conversation_view(&entry.id).await?;
        // Read older pages from the server until there are enough to show.
        while !view.at_start && older_than(&view.messages, before).count() < limit {
            self.account.load_older(&entry.id).await.map_err(fail)?;
            view = self.conversation_view(&entry.id).await?;
        }
        let shown: Vec<&MessageView> = older_than(&view.messages, before).collect();
        let skip = shown.len().saturating_sub(limit);
        let mut out = format!("# {}\n", title(&entry, &people));
        if let Some(topic) = entry.topic.as_deref().filter(|t| !t.is_empty()) {
            let _ = writeln!(out, "Topic: {topic}");
        }
        if skip > 0 || !view.at_start {
            out.push_str("(Older messages: pass the first id here as `before`.)\n");
        }
        if shown.is_empty() {
            out.push_str("\nNo messages.\n");
        }
        for message in shown.iter().skip(skip) {
            out.push('\n');
            out.push_str(&message_text(message, &people, true));
        }
        if entry.unread > 0 {
            let _ = writeln!(out, "\n{} unread; `mark_read` marks it read.", entry.unread);
        }
        Ok(out)
    }

    #[tool(
        description = "Reads a thread: the message that started it and every reply, oldest first, in Markdown."
    )]
    async fn read_thread(&self, Parameters(input): Parameters<ReadThread>) -> Outcome {
        let people = self.ready().await?;
        let thread = self.thread_view(&input.message).await?;
        let Some(root) = &thread.root else {
            return Err(format!(
                "there is no message {} that you can read",
                input.message
            ));
        };
        let mut out = String::from("# Thread\n\n");
        out.push_str(&message_text(root, &people, false));
        if thread.replies.is_empty() {
            out.push_str("\nNo replies yet.\n");
        }
        for reply in &thread.replies {
            out.push('\n');
            out.push_str(&message_text(reply, &people, false));
        }
        Ok(out)
    }

    #[tool(
        description = "Posts a message in a conversation. Write Markdown; mention people with @ and their name. Returns the new message's id once it is posted."
    )]
    async fn post_message(&self, Parameters(input): Parameters<Post>) -> Outcome {
        let people = self.ready().await?;
        let entry = self.conversation(&input.conversation).await?;
        let body = to_body(&input.text, &people)?;
        let id = self
            .account
            .post_message(&entry.id, body, &[], false)
            .await
            .map_err(fail)?;
        self.settled(&id).await?;
        Ok(format!(
            "Posted in {}: message {id}.",
            title(&entry, &people)
        ))
    }

    #[tool(
        description = "Replies to a message, in its thread. Write Markdown; mention people with @ and their name. Returns the reply's id once it is posted."
    )]
    async fn reply(&self, Parameters(input): Parameters<Reply>) -> Outcome {
        let people = self.ready().await?;
        let body = to_body(&input.text, &people)?;
        let id = self
            .account
            .post_message(&input.message, body, &[], input.also_in_channel)
            .await
            .map_err(fail)?;
        self.settled(&id).await?;
        Ok(format!("Replied to {}: message {id}.", input.message))
    }

    #[tool(
        description = "Writes to one or more people in a direct conversation, starting it if there is none, and posts the message there."
    )]
    async fn direct_message(&self, Parameters(input): Parameters<DirectMessage>) -> Outcome {
        let people = self.ready().await?;
        let body = to_body(&input.text, &people)?;
        let mut ids = Vec::new();
        for name in &input.people {
            ids.push(person(&people, name)?);
        }
        ids.sort();
        ids.dedup();
        ids.retain(|id| *id != people.me);
        let made = scribant_client_core::chat::new_id();
        let change = self
            .account
            .act(
                CHAT,
                "direct.open",
                None,
                json!({ "id": made, "participants": ids }),
            )
            .await
            .map_err(fail)?;
        self.settled(&change).await?;
        let list = self.conversations().await?;
        let conversation = list
            .starred
            .iter()
            .chain(&list.direct)
            .find(|e| e.kind == "direct" && same_people(&e.participants, &ids))
            .map(|e| e.id.clone())
            .ok_or("the direct conversation was opened, but has not reached this device yet")?;
        let id = self
            .account
            .post_message(&conversation, body, &[], false)
            .await
            .map_err(fail)?;
        self.settled(&id).await?;
        Ok(format!(
            "Posted in the direct conversation {conversation}: message {id}."
        ))
    }

    #[tool(description = "Changes the text of one of your own messages.")]
    async fn edit_message(&self, Parameters(input): Parameters<Edit>) -> Outcome {
        let people = self.ready().await?;
        let body = to_body(&input.text, &people)?;
        self.account
            .edit_message(&input.message, body, None)
            .await
            .map_err(fail)?;
        self.settled(&input.message).await?;
        Ok(format!("Changed message {}.", input.message))
    }

    #[tool(description = "Deletes one of your own messages, moving it to the trash.")]
    async fn delete_message(&self, Parameters(input): Parameters<MessageRef>) -> Outcome {
        self.ready().await?;
        self.account
            .delete_message(&input.message)
            .await
            .map_err(fail)?;
        self.settled(&input.message).await?;
        Ok(format!("Deleted message {}.", input.message))
    }

    #[tool(description = "Adds your reaction to a message, such as 👍, or takes it away.")]
    async fn react(&self, Parameters(input): Parameters<React>) -> Outcome {
        self.ready().await?;
        self.account
            .react(&input.message, &input.emoji, !input.remove)
            .await
            .map_err(fail)?;
        self.settled(&input.message).await?;
        Ok(if input.remove {
            format!("Took away {} from {}.", input.emoji, input.message)
        } else {
            format!("Reacted {} to {}.", input.emoji, input.message)
        })
    }

    #[tool(description = "Marks a conversation read, through its newest message or the one given.")]
    async fn mark_read(&self, Parameters(input): Parameters<MarkRead>) -> Outcome {
        self.ready().await?;
        let entry = self.conversation(&input.conversation).await?;
        let through = match input.through {
            Some(through) => through,
            None => self
                .conversation_view(&entry.id)
                .await?
                .messages
                .iter()
                .filter(|m| m.parent == entry.id && m.version > 0)
                .map(|m| m.id.clone())
                .max()
                .ok_or("the conversation has no messages")?,
        };
        self.account
            .mark_read(&entry.id, &through)
            .await
            .map_err(fail)?;
        self.settled(&entry.id).await?;
        Ok(format!("Marked {} read.", entry.id))
    }

    #[tool(
        description = "Your notifications, newest first: mentions of you, replies to your threads, direct messages, new mail, and issues assigned to you or changed, each with what it is about. Unread only, unless `all`."
    )]
    async fn notifications(&self, Parameters(input): Parameters<Notifications>) -> Outcome {
        let people = self.ready().await?;
        let all = self.account.notifications().await.map_err(fail)?;
        let shown: Vec<_> = all.iter().filter(|n| input.all || !n.read).collect();
        if shown.is_empty() {
            return Ok("No notifications.".into());
        }
        let titles = self.titles(&people).await?;
        let mut out = String::new();
        for n in shown {
            let who = n
                .actor
                .as_deref()
                .map_or_else(|| "someone".to_owned(), |a| people.name(a));
            let what = match (n.trigger.as_str(), n.title.as_deref()) {
                ("app", Some(title)) => title.to_owned(),
                (trigger, _) => trigger.to_owned(),
            };
            let read = if n.read { "" } else { " (unread)" };
            let object = self.account.object(&n.object).await.map_err(fail)?;
            if let Some(item) = object.as_ref().filter(|o| o.type_name == mail::MAIL_ITEM) {
                let subject = item
                    .body
                    .get("subject")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let _ = writeln!(
                    out,
                    "- [{}] {what} from {who} at {}{read}: mail item {} {subject:?}; `read_mail` reads it",
                    n.id, n.at, n.object
                );
                continue;
            }
            if let Some(o) = &object
                && let Some(issue) = self.issue_of(o).await
            {
                let _ = writeln!(
                    out,
                    "- [{}] {what} from {who} at {}{read}: issue {}; `read_issue` reads it",
                    n.id, n.at, issue
                );
                if let Some(text) = &n.text {
                    let _ = writeln!(out, "  {text}");
                }
                if let Some(body) = o.body.get("body").filter(|b| b.is_object()) {
                    let text = markdown::to_markdown(body, &|id| people.names.get(id).cloned());
                    let _ = writeln!(out, "  > {}", text.replace('\n', "\n  > "));
                }
                continue;
            }
            let place = match object.as_ref().and_then(|o| o.parent.as_deref()) {
                Some(parent) => self.place(parent, &titles).await?,
                None => titles
                    .get(&n.object)
                    .cloned()
                    .unwrap_or_else(|| format!("object {}", n.object)),
            };
            let _ = writeln!(
                out,
                "- [{}] {what} from {who} at {}{read}: message {} in {place}",
                n.id, n.at, n.object
            );
            if let Some(text) = &n.text {
                let _ = writeln!(out, "  {}", text.replace('\n', "\n  "));
            }
            if let Some(body) = object
                .as_ref()
                .and_then(|o| o.body.get("body"))
                .filter(|b| b.is_object())
            {
                let text = markdown::to_markdown(body, &|id| people.names.get(id).cloned());
                let _ = writeln!(out, "  > {}", text.replace('\n', "\n  > "));
            }
        }
        Ok(out)
    }

    #[tool(description = "Marks notifications read, by their ids from `notifications`.")]
    async fn mark_notifications_read(
        &self,
        Parameters(input): Parameters<NotificationRefs>,
    ) -> Outcome {
        self.ready().await?;
        for id in &input.ids {
            self.account
                .mark_notification(id, true)
                .await
                .map_err(fail)?;
        }
        self.settle_all().await?;
        Ok(format!("Marked {} read.", input.ids.len()))
    }

    #[tool(description = "Joins an open channel, so it shows in your list and you can post there.")]
    async fn join_channel(&self, Parameters(input): Parameters<Channel>) -> Outcome {
        let people = self.ready().await?;
        let entry = self.conversation(&input.channel).await?;
        let change = self
            .account
            .act(
                CHAT,
                "channel.join",
                Some(&entry.id),
                json!({ "channel": entry.id }),
            )
            .await
            .map_err(fail)?;
        self.settled(&change).await?;
        Ok(format!("Joined {}.", title(&entry, &people)))
    }

    #[tool(
        description = "The people and groups in the org, by name: the names `@` mentions, `direct_message` and mail take. Also the shared mailboxes, which mail is addressed to as `support@`."
    )]
    async fn people(&self) -> Outcome {
        self.ready().await?;
        let directory = device::directory(&self.account).await.map_err(fail)?;
        let mut out = String::from("## People\n");
        for p in &directory.people {
            let away = if p.active { "" } else { " (no longer active)" };
            let _ = writeln!(out, "- {}{away}", p.name);
        }
        out.push_str("\n## Groups\n");
        for g in &directory.groups {
            let _ = writeln!(out, "- {}", g.name);
        }
        let shared: Vec<String> = directory
            .mailboxes
            .iter()
            .filter_map(|m| {
                let address = m.address.as_deref()?;
                Some(match m.name.as_deref() {
                    Some(name) => format!("- {address}@ ({name})"),
                    None => format!("- {address}@"),
                })
            })
            .collect();
        if !shared.is_empty() {
            out.push_str("\n## Shared mailboxes\n");
            out.push_str(&shared.join("\n"));
            out.push('\n');
        }
        Ok(out)
    }

    #[tool(
        description = "Searches the messages you can read for words, everywhere or in one conversation. Returns each match's message id and conversation."
    )]
    async fn search(&self, Parameters(input): Parameters<Search>) -> Outcome {
        let people = self.ready().await?;
        let within = match &input.conversation {
            Some(c) => Some(self.conversation(c).await?.id),
            None => None,
        };
        let query = SearchQueryView {
            text: input.text,
            types: vec!["coldline.chat.message".into()],
            within,
            ..SearchQueryView::default()
        };
        let page = self.account.search(query, 0, 25).await.map_err(fail)?;
        if page.hits.is_empty() {
            return Ok("Nothing found.".into());
        }
        let titles = self.titles(&people).await?;
        let mut out = String::new();
        for hit in &page.hits {
            let snippet: String = hit.snippet.iter().map(|s| s.text.as_str()).collect();
            let place = match &hit.parent {
                Some(parent) => self.place(parent, &titles).await?,
                None => "the org".into(),
            };
            let _ = writeln!(
                out,
                "- message {} in {place}: {}",
                hit.id,
                snippet.replace('\n', " ")
            );
        }
        Ok(out)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for ChatTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("scribant", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Scribant Chat, Mail and Issues, as the org member this device is enrolled for. Start \
                 with `notifications`, `list_conversations` or `mailboxes`. In Chat, read with \
                 `read_conversation` and `read_thread`, and write with `post_message`, `reply` \
                 and `direct_message`. In Mail, read with `list_mail` and `read_mail`, and \
                 write with `send_mail`, `reply_mail` and `forward_mail`. In Issues, start \
                 with `issue_lists` and `list_issues`, read with `read_issue`, and write with \
                 `file_issue`, `update_issue` and `comment_issue`; `search_issues` finds \
                 them. Write Markdown, with @Name mentions. You can do only what this member \
                 may do.",
            )
    }
}

// --- Helpers on the account ---

impl ChatTools {
    /// Waits until the device is live, and returns the directory's names.
    async fn ready(&self) -> Result<People, String> {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let view = self.account.view().await.map_err(fail)?;
            match &view.connection {
                ConnectionView::Live => break,
                ConnectionView::OrgKeyMismatch | ConnectionView::SignInRefused { .. } => {
                    return Err(device::live(&self.account)
                        .await
                        .err()
                        .map_or_else(|| "not signed in".into(), |e| e.to_string()));
                }
                ConnectionView::Offline { reason, .. }
                    if tokio::time::Instant::now() >= deadline =>
                {
                    return Err(format!("cannot reach {}: {reason}", view.host));
                }
                _ if tokio::time::Instant::now() >= deadline => {
                    return Err(format!("timed out signing in to {}", view.host));
                }
                _ => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
        let view = self.account.view().await.map_err(fail)?;
        let directory = device::directory(&self.account).await.map_err(fail)?;
        Ok(People::of(&directory, &view.user))
    }

    async fn conversations(&self) -> Result<ConversationList, String> {
        match self
            .account
            .read(LiveQuery::Conversations)
            .await
            .map_err(fail)?
        {
            LiveResult::Conversations(list) => Ok(list),
            _ => Err("the conversation list could not be read".into()),
        }
    }

    /// Opens the place `id` as a screen does, and waits until the device holds it.
    async fn hold(&self, id: &str) -> Result<(), String> {
        device::hold(&self.account, id).await.map_err(fail)
    }

    async fn conversation_view(&self, id: &str) -> Result<ConversationView, String> {
        self.hold(id).await?;
        match self
            .account
            .read(LiveQuery::Conversation {
                conversation: id.to_owned(),
                newest: None,
                through: None,
            })
            .await
            .map_err(fail)?
        {
            LiveResult::Conversation(view) => Ok(view),
            _ => Err("the conversation could not be read".into()),
        }
    }

    async fn thread_view(&self, id: &str) -> Result<ThreadView, String> {
        self.hold(id).await?;
        match self
            .account
            .read(LiveQuery::Thread {
                message: id.to_owned(),
            })
            .await
            .map_err(fail)?
        {
            LiveResult::Thread(view) => Ok(*view),
            _ => Err("the thread could not be read".into()),
        }
    }

    /// The conversation `name` names: an id, or a channel's `#name`.
    async fn conversation(&self, name: &str) -> Result<ConversationEntry, String> {
        let list = self.conversations().await?;
        let all: Vec<&ConversationEntry> = list
            .starred
            .iter()
            .chain(list.spaces.iter().flat_map(|s| &s.channels))
            .chain(&list.direct)
            .chain(&list.others)
            .collect();
        let wanted = name.trim();
        if let Some(found) = all.iter().find(|e| e.id == wanted) {
            return Ok((*found).clone());
        }
        let bare = wanted.trim_start_matches('#');
        let mut matching: Vec<&&ConversationEntry> = all
            .iter()
            .filter(|e| {
                e.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(bare))
            })
            .collect();
        matching.dedup_by(|a, b| a.id == b.id);
        match matching.as_slice() {
            [one] => Ok((**one).clone()),
            [] => Err(format!(
                "no conversation {wanted:?} that you can see; `list_conversations` lists them"
            )),
            many => Err(format!(
                "more than one channel is called {wanted:?}; use its id: {}",
                many.iter()
                    .map(|e| format!("{} in {}", e.id, e.space_name.as_deref().unwrap_or("?")))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// Each conversation's title, by id.
    async fn titles(&self, people: &People) -> Result<BTreeMap<String, String>, String> {
        let list = self.conversations().await?;
        Ok(list
            .starred
            .iter()
            .chain(list.spaces.iter().flat_map(|s| &s.channels))
            .chain(&list.direct)
            .chain(&list.others)
            .map(|e| (e.id.clone(), title(e, people)))
            .collect())
    }

    /// Where a message whose parent is `parent` is: a conversation, or a thread in one.
    async fn place(
        &self,
        parent: &str,
        titles: &BTreeMap<String, String>,
    ) -> Result<String, String> {
        if let Some(title) = titles.get(parent) {
            return Ok(title.clone());
        }
        let above = self.account.object(parent).await.map_err(fail)?;
        Ok(match above.and_then(|o| o.parent) {
            Some(conversation) => format!(
                "the thread of message {parent} in {}",
                titles
                    .get(&conversation)
                    .cloned()
                    .unwrap_or_else(|| format!("conversation {conversation}"))
            ),
            None => format!("conversation {parent}"),
        })
    }

    /// Waits until the server has answered the changes about `object`, a change's or an
    /// object's id, and the device holds the result. A refusal is the tool's error; the
    /// refused change is discarded, so it is not tried again.
    async fn settled(&self, object: &str) -> Result<(), String> {
        self.settle(Some(object)).await
    }

    /// Waits until every change in the outbox has been answered.
    async fn settle_all(&self) -> Result<(), String> {
        self.settle(None).await
    }

    /// Waits for the changes `about` names, by the change's id or its object's, or for every
    /// change. The core undoes most refused changes itself and keeps why (decision 0148); one
    /// it keeps, such as a message posted, is discarded here, so it is not tried again.
    async fn settle(&self, about: Option<&str>) -> Result<(), String> {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let entries = self.account.outbox().await.map_err(fail)?;
            let ours: Vec<&OutboxEntryView> = entries
                .iter()
                .filter(|e| about.is_none_or(|a| e.id == a || e.object == a))
                .collect();
            if let Some(refused) = ours.iter().find(|e| e.status == OutboxStatus::Refused) {
                let why = device::refusal(refused.refusal.as_ref());
                self.account.discard(&refused.id).await.map_err(fail)?;
                return Err(format!("the server refused it: {why}"));
            }
            if ours.is_empty() {
                // Undone in the same step as it left the outbox, so the reason is here now.
                let undone = self
                    .account
                    .take_undone(about.map(str::to_owned))
                    .await
                    .map_err(fail)?;
                if let Some(undone) = undone.first() {
                    let why = device::refusal(Some(&undone.refusal));
                    return Err(format!("the server refused it: {why}"));
                }
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return if ours.iter().all(|e| e.status == OutboxStatus::Committed) {
                    Ok(())
                } else {
                    Err("the server has not answered yet; it is sent when it can be".into())
                };
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

// --- Formatting ---

fn fail(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn to_body(text: &str, people: &People) -> Result<Value, String> {
    markdown::to_rich_text(text, &people.mentionable).map_err(fail)
}

/// The id of the person called `name`.
fn person(people: &People, name: &str) -> Result<String, String> {
    let name = name.trim().trim_start_matches('@');
    let found: Vec<&Mentionable> = people
        .mentionable
        .iter()
        .filter(|p| !p.group && p.name.eq_ignore_ascii_case(name))
        .collect();
    match found.as_slice() {
        [one] => Ok(one.id.to_string()),
        [] => Err(format!(
            "no active person called {name:?}; `people` lists them"
        )),
        _ => Err(format!("more than one person is called {name:?}")),
    }
}

fn same_people(a: &[String], b: &[String]) -> bool {
    let mut a = a.to_vec();
    a.sort();
    a == b
}

fn title(entry: &ConversationEntry, people: &People) -> String {
    match &entry.name {
        Some(name) => format!("#{name}"),
        None if entry.participants.is_empty() => "your own notes".into(),
        None => format!(
            "direct with {}",
            entry
                .participants
                .iter()
                .map(|p| people.name(p))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn entry_line(entry: &ConversationEntry, people: &People) -> String {
    let mut line = format!("- {} — {}", title(entry, people), entry.id);
    if entry.kind != "open" && entry.kind != "direct" {
        let _ = write!(line, " ({})", entry.kind);
    }
    if entry.unread > 0 {
        let _ = write!(line, ", {} unread", entry.unread);
    }
    if entry.mentions > 0 {
        let _ = write!(line, ", {} for you", entry.mentions);
    }
    if entry.archived {
        line.push_str(", archived");
    }
    if let Some(topic) = entry.topic.as_deref().filter(|t| !t.is_empty()) {
        let _ = write!(line, ": {topic}");
    }
    line.push('\n');
    line
}

/// A system notice in words, as the app shows it.
fn notice_text(notice: &str, who: &str, message: &MessageView, people: &People) -> String {
    let subject = message
        .notice_subject
        .as_deref()
        .map_or_else(|| "someone".to_owned(), |s| people.name(s));
    let text = message.notice_text.as_deref().unwrap_or_default();
    match notice {
        "joined" => format!("{who} joined"),
        "left" => format!("{who} left"),
        "added" => format!("{who} added {subject}"),
        "removed" => format!("{who} removed {subject}"),
        "created" => format!("{who} made this channel"),
        "renamed" => format!("{who} renamed the channel to {text}"),
        "topic" => format!("{who} changed the topic: {text}"),
        "archived" => format!("{who} archived the channel"),
        "unarchived" => format!("{who} unarchived the channel"),
        _ => format!("{who} changed the channel"),
    }
}

fn older_than<'m>(
    messages: &'m [MessageView],
    before: Option<&'m str>,
) -> impl Iterator<Item = &'m MessageView> {
    messages
        .iter()
        .filter(move |m| before.is_none_or(|b| m.id.as_str() < b))
}

/// One message: a heading line, then its Markdown.
fn message_text(message: &MessageView, people: &People, in_conversation: bool) -> String {
    let author = people.name(&message.author);
    let mut out = format!("### {author} · {} · id {}", message.created_at, message.id);
    if message.edited {
        out.push_str(" · edited");
    }
    if message.pinned {
        out.push_str(" · pinned");
    }
    if message.pending {
        out.push_str(" · sending");
    }
    if in_conversation && message.also_in_channel {
        let _ = write!(out, " · a reply to {}", message.parent);
    }
    out.push('\n');
    if let Some(notice) = &message.notice {
        let _ = writeln!(out, "({})", notice_text(notice, &author, message, people));
    } else if let Some(body) = &message.body {
        out.push_str(&markdown::to_markdown(body, &|id| {
            people.names.get(id).cloned()
        }));
        out.push('\n');
    }
    // What follows is about the message, not in it: a blank line keeps it out of a list.
    let about_start = out.len();
    out.push('\n');
    if !message.reactions.is_empty() {
        let reactions: Vec<String> = message
            .reactions
            .iter()
            .map(|r| {
                format!(
                    "{} {}",
                    r.emoji,
                    r.people
                        .iter()
                        .map(|p| people.name(p))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect();
        let _ = writeln!(out, "Reactions: {}", reactions.join("; "));
    }
    if in_conversation && message.replies > 0 {
        let repliers: Vec<String> = message.repliers.iter().map(|p| people.name(p)).collect();
        let _ = writeln!(
            out,
            "Thread: {} {} from {}; `read_thread` with id {}",
            message.replies,
            if message.replies == 1 {
                "reply"
            } else {
                "replies"
            },
            repliers.join(", "),
            message.id
        );
    }
    if let Some(refused) = &message.refused {
        let _ = writeln!(
            out,
            "Not posted: {}",
            device::refusal(Some(&refused.refusal))
        );
    }
    if out.len() == about_start + 1 {
        out.truncate(about_start);
    }
    out
}
