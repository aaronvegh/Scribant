//! Mail's tools in `scribant mcp` (spec 8.3, decisions 0063 and 0070): the user's mailboxes and
//! their lists, mail conversations read as Markdown, and sending, replying and forwarding, with
//! what Mail lets a member do to mail: read marks, filing, stars, labels, approvals and claims.
//!
//! As with Chat's tools, reads come from the device's synced store, changes go through the
//! outbox, and a tool that changes something waits for the server's answer.
//!
//! Mail names people by its own principals: a person's mail goes to their mailbox's audience. So
//! names are shown, and taken, as the app shows them: a person by name, a group by name, and a
//! role mailbox as its address with an `@`, such as `support@`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::schemars::JsonSchema;
use rmcp::{tool, tool_router};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::{
    Composed, MailConversationView, MailDraftView, MailFolder, MailItemView, MailList,
    MailNavigation, MailRow, MailSettings, MailTicket, MailboxEntry,
};
use scribant_client_core::markdown;
use scribant_client_core::view::{DirectoryView, SearchQueryView};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ChatTools, Outcome, PATIENCE, People, fail, to_body};
use crate::device;

/// The mail item type, as notifications and search name it.
pub(super) const MAIL_ITEM: &str = "coldline.mail.item";

/// How many conversations a list shows when it is not told, and at most.
const DEFAULT_ROWS: usize = 30;
const MAX_ROWS: usize = 200;

/// Names for mail: people, groups and mailboxes, from the directory.
pub(super) struct MailNames {
    people: People,
    /// Each mailbox's audience, by the name the app shows for it.
    audiences: BTreeMap<String, String>,
    /// Role mailboxes: their address, lowercased, and their audience.
    addresses: BTreeMap<String, String>,
}

impl MailNames {
    pub(super) fn of(directory: &DirectoryView, people: People) -> Self {
        let mut audiences = BTreeMap::new();
        let mut addresses = BTreeMap::new();
        for m in &directory.mailboxes {
            let name = match (&m.address, &m.user, &m.name) {
                (Some(address), _, _) => {
                    addresses.insert(address.to_lowercase(), m.audience.clone());
                    format!("{address}@")
                }
                (None, Some(user), _) => people.name(user),
                (None, None, Some(name)) => name.clone(),
                (None, None, None) => format!("a mailbox ({})", m.id),
            };
            audiences.insert(m.audience.clone(), name);
        }
        Self {
            people,
            audiences,
            addresses,
        }
    }

    /// The name of a person, group or mailbox's audience.
    pub(super) fn name(&self, id: &str) -> String {
        self.audiences
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.people.name(id))
    }

    fn names(&self, ids: &[String]) -> String {
        ids.iter()
            .map(|id| self.name(id))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The principal `name` names, to address mail to: a role mailbox as `support@`, a
    /// person or a group by name, or any of them by id.
    fn recipient(&self, name: &str) -> Result<String, String> {
        let wanted = name.trim().trim_start_matches('@');
        if self.audiences.contains_key(wanted) || self.people.names.contains_key(wanted) {
            return Ok(wanted.to_owned());
        }
        let address = wanted.strip_suffix('@').unwrap_or(wanted).to_lowercase();
        let mailbox = self.addresses.get(&address);
        let named: Vec<&super::Mentionable> = self
            .people
            .mentionable
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case(wanted))
            .collect();
        match (mailbox, named.as_slice()) {
            (Some(audience), []) => Ok(audience.clone()),
            (None, [one]) => Ok(one.id.to_string()),
            (None, []) => Err(format!(
                "no active person, group or shared mailbox called {wanted:?}; `people` lists them"
            )),
            _ => Err(format!(
                "more than one person, group or mailbox is called {wanted:?}"
            )),
        }
    }

    fn recipients(&self, names: &[String]) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = Vec::new();
        for name in names {
            let id = self.recipient(name)?;
            if !out.contains(&id) {
                out.push(id);
            }
        }
        Ok(out)
    }

    /// How a mailbox of the user's is called.
    fn mailbox(&self, m: &MailboxEntry) -> String {
        match (&m.address, &m.user) {
            (Some(address), _) => format!("{address}@"),
            (None, Some(user)) if m.own => format!("your mailbox ({})", self.people.name(user)),
            (None, Some(user)) => format!("{}'s mailbox", self.people.name(user)),
            (None, None) => m.name.clone().unwrap_or_else(|| self.name(&m.audience)),
        }
    }
}

// --- Tool inputs ---

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct ListMail {
    /// The mailbox: your own when not given; a shared mailbox as `support@`; a mailbox you
    /// are a delegate for by its person's name; or a mailbox's id from `mailboxes`.
    mailbox: Option<String>,
    /// Which list: `inbox` (when not given), `sent`, `archive`, `trash`, `starred`, `drafts`, or one
    /// of your folders or labels by name.
    list: Option<String>,
    /// Only conversations with mail you have not read.
    #[serde(default)]
    unread_only: bool,
    /// Only conversations waiting on you, or on your decision; in `sent`, those waiting on
    /// others.
    #[serde(default)]
    needs_reply: bool,
    /// How many conversations to show, newest first; 30 when not given, at most 200.
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct ReadMail {
    /// The conversation's id, or any mail item's id in it.
    conversation: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct SearchMail {
    /// The words to find in subjects and in the mail itself.
    text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct SendMail {
    /// Who it goes to: people and groups by name, shared mailboxes as `support@`.
    to: Vec<String>,
    /// Copied to, as `to`.
    #[serde(default)]
    cc: Vec<String>,
    /// Copied to without the others seeing, as `to`.
    #[serde(default)]
    bcc: Vec<String>,
    /// Its subject.
    subject: String,
    /// The mail, in Markdown, with `@Name` mentions.
    text: String,
    /// The mailbox to send from: your own when not given, or a shared mailbox you are in, as
    /// `support@`.
    from: Option<String>,
    #[serde(flatten)]
    options: Options,
    /// Send it later instead, at this time (RFC 3339, within a year). It waits as a draft
    /// until then.
    send_at: Option<String>,
}

/// What any mail may ask for.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct Options {
    /// `high` or `low`; normal when not given.
    importance: Option<String>,
    /// Ask for a response by this time (RFC 3339): it waits on its recipients until they
    /// answer.
    respond_by: Option<String>,
    /// Ask each recipient to approve or decline it, once.
    #[serde(default)]
    ask_approval: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct ReplyMail {
    /// The id of the mail item to answer.
    item: String,
    /// The reply, in Markdown, with `@Name` mentions.
    text: String,
    /// Reply to everyone on it, not only its sender.
    #[serde(default)]
    all: bool,
    #[serde(flatten)]
    options: Options,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct ForwardMail {
    /// The id of the mail item to forward.
    item: String,
    /// Who it goes to, as `send_mail` takes them.
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    bcc: Vec<String>,
    /// Words above the forwarded mail, in Markdown.
    text: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct MarkMail {
    /// The conversation's id, or any mail item's id in it.
    conversation: String,
    /// Mark its newest item unread again, instead of marking it all read.
    #[serde(default)]
    unread: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct FileMail {
    /// The conversation's id, or any mail item's id in it.
    conversation: String,
    /// Where: `inbox`, `archive`, `trash`, or one of your folders by name.
    folder: String,
    /// The mailbox it is filed in: the one it reached you through when not given.
    mailbox: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct StarMail {
    /// The mail item's id.
    item: String,
    /// Take the star away instead.
    #[serde(default)]
    remove: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct LabelMail {
    /// The mail item's id.
    item: String,
    /// One of your labels, by name.
    label: String,
    /// Take the label away instead.
    #[serde(default)]
    remove: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct DecideMail {
    /// The id of the mail item asking you to approve or decline it.
    item: String,
    /// `approve` or `decline`. It is final.
    decision: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct ClaimMail {
    /// The conversation's id, or any mail item's id in it.
    conversation: String,
    /// `claim` it, `release` your claim, mark it `done`, or `reopen` it.
    action: String,
    /// The shared mailbox, as `support@`: the one it reached you through when not given.
    mailbox: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct SetTicket {
    /// The ticket's conversation id, or any mail item's id in it.
    conversation: String,
    /// `new`, `open`, `waiting` (on the customer) or `solved`.
    status: Option<String>,
    /// `low`, `normal`, `high` or `urgent`.
    priority: Option<String>,
    /// The support mailbox, as `support@`: the one the ticket is in when not given.
    mailbox: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct LinkIssue {
    /// The ticket's conversation id, or any mail item's id in it.
    conversation: String,
    /// The issue, by its key (`BUG-142`) or id.
    issue: String,
    /// True to say the ticket no longer reports it.
    #[serde(default)]
    unlink: bool,
    /// The support mailbox, as `support@`: the one the ticket is in when not given.
    mailbox: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct WriteNote {
    /// The ticket's conversation id, or any mail item's id in it.
    conversation: String,
    /// The note, in Markdown, with `@Name` mentions.
    text: String,
    /// The support mailbox, as `support@`: the one the ticket is in when not given.
    mailbox: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct DraftRef {
    /// The draft's id, from `list_mail` with `list` set to `drafts`.
    draft: String,
}

// --- Tools ---

#[tool_router(router = mail_router, vis = "pub(super)")]
impl ChatTools {
    #[tool(
        description = "Your mailboxes: your own, the shared mailboxes you are in, and those you are a delegate for, each with its unread count. Also your folders and labels, and how many drafts you have."
    )]
    async fn mailboxes(&self) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let mut out = String::from("## Mailboxes\n");
        for m in &nav.mailboxes {
            let unread = if m.unread > 0 {
                format!(" · {} unread", m.unread)
            } else {
                String::new()
            };
            let support = m.ticket_key.as_ref().map_or_else(String::new, |key| {
                format!(" · support: tickets {key}-1, {key}-2, …")
            });
            let _ = writeln!(out, "- {} · id {}{unread}{support}", names.mailbox(m), m.id);
            if !m.delegates.is_empty() {
                let _ = writeln!(out, "  Delegates: {}", names.names(&m.delegates));
            }
        }
        if !nav.folders.is_empty() {
            out.push_str("\n## Folders\n");
            for f in &nav.folders {
                let _ = writeln!(out, "- {}", f.name);
            }
        }
        if !nav.labels.is_empty() {
            out.push_str("\n## Labels\n");
            for l in &nav.labels {
                let _ = writeln!(out, "- {}", l.name);
            }
        }
        if nav.drafts > 0 {
            let _ = writeln!(
                out,
                "\n{} drafts; `list_mail` with `list` set to `drafts` shows them.",
                nav.drafts
            );
        }
        Ok(out)
    }

    #[tool(
        description = "Lists a mailbox's conversations, newest first: for each, its id, who it is from (in Sent, who it went to), the subject, the start of the newest mail and its time, and whether it is unread, waiting on a reply or on your decision, or claimed."
    )]
    async fn list_mail(&self, Parameters(input): Parameters<ListMail>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let mailbox = mailbox_named(&nav, &names, input.mailbox.as_deref())?;
        let list = input.list.as_deref().unwrap_or("inbox").trim();
        if list.eq_ignore_ascii_case("drafts") {
            return self.drafts(&names).await;
        }
        let folder = folder_named(&nav, list)?;
        let sent = folder == MailFolder::Sent;
        let limit = input.limit.unwrap_or(DEFAULT_ROWS).clamp(1, MAX_ROWS);
        let keep = |row: &MailRow| {
            (!input.unread_only || row.unread)
                && (!input.needs_reply
                    || if sent {
                        row.waiting_on_others.is_some()
                    } else {
                        row.waiting_on_me.is_some() || row.awaiting_decision
                    })
        };
        let mut rows = self.mail_list(&mailbox.id, &folder).await?;
        // Read older mail from the server until there is enough to show.
        while !rows.at_start && rows.rows.iter().filter(|r| keep(r)).count() < limit {
            let Some(container) = &nav.container else {
                break;
            };
            self.account.load_older(container).await.map_err(fail)?;
            rows = self.mail_list(&mailbox.id, &folder).await?;
        }
        let mut out = format!("# {} · {list}\n", names.mailbox(mailbox));
        let shown: Vec<&MailRow> = rows.rows.iter().filter(|r| keep(r)).take(limit).collect();
        if shown.is_empty() {
            out.push_str("\nNothing here.\n");
        }
        for row in shown {
            out.push_str(&row_line(row, &names, &nav, sent));
        }
        Ok(out)
    }

    #[tool(
        description = "Reads a mail conversation, oldest first: each item with its id, sender, recipients, time and what it asks, then its words in Markdown. Does not mark it read; `mark_mail_read` does, which tells senders you opened it."
    )]
    async fn read_mail(&self, Parameters(input): Parameters<ReadMail>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (conversation, view) = self.mail_conversation(&input.conversation).await?;
        let Some(first) = view.items.first() else {
            return Err(format!(
                "there is no mail {} that you can read",
                input.conversation
            ));
        };
        let mut out = format!("# {}\nConversation {conversation}\n", first.subject);
        for ticket in &first.tickets {
            let _ = writeln!(out, "{}", ticket_line(ticket, &names, &nav));
        }
        let mut claims = BTreeMap::new();
        for item in &view.items {
            for claim in &item.claims {
                claims.insert(claim.mailbox.clone(), claim.clone());
            }
        }
        for claim in claims.values() {
            let mailbox = nav
                .mailboxes
                .iter()
                .find(|m| m.id == claim.mailbox)
                .map_or_else(|| claim.mailbox.clone(), |m| names.mailbox(m));
            let done = if claim.done { ", and done" } else { "" };
            let _ = writeln!(
                out,
                "Claimed in {mailbox} by {}{done}.",
                names.name(&claim.by)
            );
        }
        for item in &view.items {
            out.push('\n');
            out.push_str(&item_text(item, first, &names, &nav));
        }
        let unread = view.items.iter().filter(|i| !i.read && !i.pending).count();
        if unread > 0 {
            let _ = writeln!(out, "\n{unread} unread; `mark_mail_read` marks them read.");
        }
        if !view.drafts.is_empty() {
            let _ = writeln!(
                out,
                "\nYou have {} draft(s) in this conversation.",
                view.drafts.len()
            );
        }
        Ok(out)
    }

    #[tool(
        description = "Searches the mail you can read for words in its subject or text. Returns each match's item id and conversation."
    )]
    async fn search_mail(&self, Parameters(input): Parameters<SearchMail>) -> Outcome {
        let names = self.mail_names().await?;
        let query = SearchQueryView {
            text: input.text,
            types: vec![MAIL_ITEM.into()],
            ..SearchQueryView::default()
        };
        let page = self.account.search(query, 0, 25).await.map_err(fail)?;
        if page.hits.is_empty() {
            return Ok("Nothing found.".into());
        }
        let mut out = String::new();
        for hit in &page.hits {
            let snippet: String = hit.snippet.iter().map(|s| s.text.as_str()).collect();
            let object = self.account.object(&hit.id).await.map_err(fail)?;
            let (conversation, from) = object.as_ref().map_or_else(
                || (hit.id.clone(), String::new()),
                |o| {
                    (
                        conversation_of(&o.id, &o.body),
                        o.body
                            .get("from")
                            .and_then(Value::as_str)
                            .map(|f| format!(" from {}", names.name(f)))
                            .unwrap_or_default(),
                    )
                },
            );
            let _ = writeln!(
                out,
                "- item {} in conversation {conversation}{from}: {:?}: {}",
                hit.id,
                hit.title.as_deref().unwrap_or(""),
                snippet.replace('\n', " ")
            );
        }
        Ok(out)
    }

    #[tool(
        description = "Sends new mail, from your own mailbox or a shared one you are in. Write Markdown. Returns the item's id once Mail has taken it; with `send_at`, the draft's id."
    )]
    async fn send_mail(&self, Parameters(input): Parameters<SendMail>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let from = mailbox_named(&nav, &names, input.from.as_deref())?;
        let mut body = to_body(&input.text, &names.people)?;
        if let Some(signature) = self.signature(&from.id).await? {
            append(&mut body, &signature);
        }
        let mail = Composed {
            from: Some(from.id.clone()),
            subject: input.subject.trim().to_owned(),
            body: Some(body),
            to: names.recipients(&input.to)?,
            cc: names.recipients(&input.cc)?,
            bcc: names.recipients(&input.bcc)?,
            ..options(input.options)?
        };
        if mail.to.is_empty() && mail.cc.is_empty() && mail.bcc.is_empty() {
            return Err("the mail has no recipients".into());
        }
        if let Some(at) = input.send_at.as_deref() {
            let id = self
                .account
                .save_mail_draft(None, &mail, Some(at))
                .await
                .map_err(fail)?;
            self.settle_all().await?;
            return Ok(format!(
                "Scheduled to send at {at}: draft {id}. `discard_draft` cancels it."
            ));
        }
        self.send(&mail).await
    }

    #[tool(
        description = "Replies to a mail item, in its conversation: to its sender, or with `all` to everyone on it. It is sent from the mailbox the item reached you through. Write Markdown."
    )]
    async fn reply_mail(&self, Parameters(input): Parameters<ReplyMail>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (_, view) = self.mail_conversation(&input.item).await?;
        let item = found(&view, &input.item)?;
        if item.auto.is_some() {
            return Err("this mail was sent by Mail itself, and is not answered".into());
        }
        if item.note {
            return Err(
                "this is an internal note, which is not answered; reply to the customer's mail, or add a note with `write_note`"
                    .into(),
            );
        }
        let from = reached_through(&nav, &names, &view.items)?;
        let asked = options(input.options)?;
        let mail = Composed {
            from: Some(from.id.clone()),
            body: Some(to_body(&input.text, &names.people)?),
            importance: asked.importance,
            respond_by: asked.respond_by,
            approval: asked.approval,
            ..reply_to(item, input.all, &mine(&nav, &names))
        };
        self.send(&mail).await
    }

    #[tool(
        description = "Forwards a mail item, with your words above it, from the mailbox it reached you through."
    )]
    async fn forward_mail(&self, Parameters(input): Parameters<ForwardMail>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (_, view) = self.mail_conversation(&input.item).await?;
        let item = found(&view, &input.item)?;
        let from = reached_through(&nav, &names, &view.items)?;
        let mut body = match input.text.as_deref().filter(|t| !t.trim().is_empty()) {
            Some(text) => to_body(text, &names.people)?,
            None => json!({ "type": "doc", "content": [] }),
        };
        if let Some(original) = &item.body {
            append(&mut body, original);
        }
        let mail = Composed {
            from: Some(from.id.clone()),
            subject: prefixed("Fwd:", &item.subject),
            body: Some(body),
            to: names.recipients(&input.to)?,
            cc: names.recipients(&input.cc)?,
            bcc: names.recipients(&input.bcc)?,
            forwarded: Some(item.id.clone()),
            ..Composed::default()
        };
        if mail.to.is_empty() && mail.cc.is_empty() && mail.bcc.is_empty() {
            return Err("the mail has no recipients".into());
        }
        self.send(&mail).await
    }

    #[tool(
        description = "Marks a mail conversation read, which tells each sender once that you opened their mail; or with `unread`, marks its newest item unread again."
    )]
    async fn mark_mail_read(&self, Parameters(input): Parameters<MarkMail>) -> Outcome {
        self.ready().await?;
        let (conversation, view) = self.mail_conversation(&input.conversation).await?;
        let items: Vec<String> = if input.unread {
            view.items
                .last()
                .map(|i| i.id.clone())
                .into_iter()
                .collect()
        } else {
            view.items
                .iter()
                .filter(|i| !i.read && !i.pending)
                .map(|i| i.id.clone())
                .collect()
        };
        if items.is_empty() {
            return Ok(format!("Conversation {conversation} was already read."));
        }
        self.account
            .mark_mail_read(&items, !input.unread)
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        Ok(if input.unread {
            format!("Marked conversation {conversation} unread.")
        } else {
            format!("Marked {} item(s) in {conversation} read.", items.len())
        })
    }

    #[tool(
        description = "Files a mail conversation in a mailbox of yours: in `inbox`, `archive`, `trash`, or one of your folders by name. Only the person can empty the Trash."
    )]
    async fn file_mail(&self, Parameters(input): Parameters<FileMail>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (conversation, view) = self.mail_conversation(&input.conversation).await?;
        let mailbox = match input.mailbox.as_deref() {
            Some(name) => mailbox_named(&nav, &names, Some(name))?,
            None => reached_through(&nav, &names, &view.items)?,
        };
        let folder = match input.folder.trim() {
            f if f.eq_ignore_ascii_case("inbox") => "inbox".to_owned(),
            f if f.eq_ignore_ascii_case("archive") => "archive".to_owned(),
            f if f.eq_ignore_ascii_case("trash") => "trash".to_owned(),
            f => nav
                .folders
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case(f))
                .map(|x| x.id.clone())
                .ok_or_else(|| format!("no folder called {f:?}; `mailboxes` lists your folders"))?,
        };
        let items: Vec<String> = view.items.iter().map(|i| i.id.clone()).collect();
        self.account
            .file_mail(&items, &mailbox.id, &folder)
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        Ok(format!(
            "Filed conversation {conversation} in {} of {}.",
            input.folder.trim(),
            names.mailbox(mailbox)
        ))
    }

    #[tool(description = "Stars a mail item for you, or takes the star away.")]
    async fn star_mail(&self, Parameters(input): Parameters<StarMail>) -> Outcome {
        self.ready().await?;
        self.account
            .star_mail(&input.item, !input.remove)
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        Ok(format!(
            "{} item {}.",
            if input.remove { "Unstarred" } else { "Starred" },
            input.item
        ))
    }

    #[tool(description = "Puts one of your labels on a mail item, or takes it off.")]
    async fn label_mail(&self, Parameters(input): Parameters<LabelMail>) -> Outcome {
        self.ready().await?;
        let nav = self.navigation().await?;
        let wanted = input.label.trim();
        let label = nav
            .labels
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(wanted))
            .ok_or_else(|| format!("no label called {wanted:?}; `mailboxes` lists your labels"))?;
        self.account
            .label_mail(&input.item, &label.id, !input.remove)
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        Ok(format!(
            "{} {} {} item {}.",
            if input.remove { "Took" } else { "Put" },
            label.name,
            if input.remove { "off" } else { "on" },
            input.item
        ))
    }

    #[tool(
        description = "Approves or declines a mail item that asks you to. Each recipient answers once, and the answer is final."
    )]
    async fn decide_mail(&self, Parameters(input): Parameters<DecideMail>) -> Outcome {
        self.ready().await?;
        let approve = match input.decision.trim().to_lowercase().as_str() {
            "approve" | "approved" => true,
            "decline" | "declined" => false,
            other => return Err(format!("{other:?} is not `approve` or `decline`")),
        };
        self.account
            .decide_mail(&input.item, approve)
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        Ok(format!(
            "{} item {}.",
            if approve { "Approved" } else { "Declined" },
            input.item
        ))
    }

    #[tool(
        description = "In a shared mailbox, claims a conversation so the others know you have it, lets your claim go, marks it done, or reopens it."
    )]
    async fn claim_mail(&self, Parameters(input): Parameters<ClaimMail>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (conversation, view) = self.mail_conversation(&input.conversation).await?;
        let mailbox = if let Some(name) = input.mailbox.as_deref() {
            mailbox_named(&nav, &names, Some(name))?
        } else {
            let shared: Vec<&MailboxEntry> = in_conversation(&nav, &view.items)
                .into_iter()
                .filter(|m| !m.own)
                .collect();
            match shared.as_slice() {
                [one] => *one,
                [] => return Err("this conversation is in none of your shared mailboxes".into()),
                _ => return Err("it is in more than one shared mailbox; name one".into()),
            }
        };
        let done = match input.action.trim().to_lowercase().as_str() {
            "claim" => {
                self.account
                    .claim_mail(&conversation, &mailbox.id, true)
                    .await
            }
            "release" => {
                self.account
                    .claim_mail(&conversation, &mailbox.id, false)
                    .await
            }
            "done" => {
                self.account
                    .mail_done(&conversation, &mailbox.id, true)
                    .await
            }
            "reopen" => {
                self.account
                    .mail_done(&conversation, &mailbox.id, false)
                    .await
            }
            other => {
                return Err(format!(
                    "{other:?} is not `claim`, `release`, `done` or `reopen`"
                ));
            }
        };
        done.map_err(fail)?;
        self.settle_all().await?;
        Ok(format!(
            "Did {} on conversation {conversation} in {}.",
            input.action.trim(),
            names.mailbox(mailbox)
        ))
    }

    #[tool(
        description = "Sets a support ticket's status (`new`, `open`, `waiting` on the customer, `solved`), its priority (`low`, `normal`, `high`, `urgent`), or both. Its assignee is told. Replying to the customer sets it `waiting` by itself, and the customer's next mail opens it again."
    )]
    async fn set_ticket(&self, Parameters(input): Parameters<SetTicket>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (conversation, view) = self.mail_conversation(&input.conversation).await?;
        let ticket = ticket_in(&view, &nav, &names, input.mailbox.as_deref())?;
        let status = input
            .status
            .as_deref()
            .map(str::trim)
            .map(str::to_lowercase);
        let priority = input
            .priority
            .as_deref()
            .map(str::trim)
            .map(str::to_lowercase);
        self.account
            .set_ticket(
                &conversation,
                &ticket.mailbox,
                status.as_deref(),
                priority.as_deref(),
            )
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        let (_, view) = self.mail_conversation(&conversation).await?;
        let now = ticket_in(&view, &nav, &names, input.mailbox.as_deref())?;
        Ok(ticket_line(now, &names, &nav))
    }

    #[tool(
        description = "Says a support ticket reports an issue, by the issue's key (`BUG-142`), or with `unlink` that it no longer does. The issue then shows the ticket and counts its customer as waiting, and the ticket shows the issue's status, so you can tell the customer when it is fixed. You must be able to see the issue."
    )]
    async fn link_issue(&self, Parameters(input): Parameters<LinkIssue>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (conversation, view) = self.mail_conversation(&input.conversation).await?;
        let ticket = ticket_in(&view, &nav, &names, input.mailbox.as_deref())?;
        let wanted = input.issue.trim();
        let found = self.account.find_issues(wanted).await.map_err(fail)?;
        let issue = found
            .iter()
            .find(|i| i.key.eq_ignore_ascii_case(wanted) || i.id == wanted)
            .ok_or_else(|| format!("no issue {wanted} that you can see"))?;
        self.account
            .link_ticket_issue(&conversation, &ticket.mailbox, &issue.id, !input.unlink)
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        let (_, view) = self.mail_conversation(&conversation).await?;
        let now = ticket_in(&view, &nav, &names, input.mailbox.as_deref())?;
        Ok(ticket_line(now, &names, &nav))
    }

    #[tool(
        description = "Writes an internal note in a support ticket: only the support mailbox's people read it, and it is never sent to the customer. The ticket's assignee is told. Write Markdown."
    )]
    async fn write_note(&self, Parameters(input): Parameters<WriteNote>) -> Outcome {
        let names = self.mail_names().await?;
        let nav = self.navigation().await?;
        let (_, view) = self.mail_conversation(&input.conversation).await?;
        let ticket = ticket_in(&view, &nav, &names, input.mailbox.as_deref())?;
        let mailbox = nav
            .mailboxes
            .iter()
            .find(|m| m.id == ticket.mailbox)
            .ok_or("you are not in the ticket's mailbox")?;
        let newest = view.items.last().ok_or("the conversation is empty")?;
        let first = view.items.first().ok_or("the conversation is empty")?;
        let mail = Composed {
            from: Some(mailbox.id.clone()),
            subject: prefixed("Re:", &first.subject),
            body: Some(to_body(&input.text, &names.people)?),
            to: vec![mailbox.audience.clone()],
            reply_to: Some(newest.id.clone()),
            note: true,
            ..Composed::default()
        };
        let id = self.account.send_mail(None, &mail).await.map_err(fail)?;
        self.settled(&id).await?;
        Ok(format!(
            "Wrote a note in {}: item {id}. It is never sent.",
            number(ticket)
        ))
    }

    #[tool(
        description = "Discards one of your mail drafts, and cancels it if it was scheduled to send."
    )]
    async fn discard_draft(&self, Parameters(input): Parameters<DraftRef>) -> Outcome {
        self.ready().await?;
        self.account
            .clear_mail_draft(&input.draft)
            .await
            .map_err(fail)?;
        self.settle_all().await?;
        Ok(format!("Discarded draft {}.", input.draft))
    }
}

// --- Helpers on the account ---

impl ChatTools {
    pub(super) async fn mail_names(&self) -> Result<MailNames, String> {
        let people = self.ready().await?;
        let directory = device::directory(&self.account).await.map_err(fail)?;
        Ok(MailNames::of(&directory, people))
    }

    /// Mail's navigation, once the user has a mailbox: opening Mail makes it, as in the app.
    async fn navigation(&self) -> Result<MailNavigation, String> {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        let mut asked = false;
        loop {
            let LiveResult::MailNavigation(nav) = self
                .account
                .read(LiveQuery::MailNavigation)
                .await
                .map_err(fail)?
            else {
                return Err("Mail's mailboxes could not be read".into());
            };
            if nav.mailboxes.iter().any(|m| m.own) {
                return Ok(nav);
            }
            if !asked {
                asked = true;
                self.account.open_mailbox().await.map_err(fail)?;
                self.settle_all().await?;
            }
            if tokio::time::Instant::now() >= deadline {
                return Err("your mailbox has not reached this device yet".into());
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    async fn mail_list(&self, mailbox: &str, folder: &MailFolder) -> Result<MailList, String> {
        match self
            .account
            .read(LiveQuery::MailList {
                mailbox: mailbox.to_owned(),
                folder: folder.clone(),
            })
            .await
            .map_err(fail)?
        {
            LiveResult::MailList(list) => Ok(list),
            _ => Err("the list could not be read".into()),
        }
    }

    /// The conversation an item or conversation id names, and its items.
    async fn mail_conversation(&self, id: &str) -> Result<(String, MailConversationView), String> {
        let id = id.trim();
        let object = self
            .account
            .object(id)
            .await
            .map_err(fail)?
            .filter(|o| o.type_name == MAIL_ITEM)
            .ok_or_else(|| format!("there is no mail {id} that you can read"))?;
        let conversation = conversation_of(&object.id, &object.body);
        match self
            .account
            .read(LiveQuery::MailConversation {
                conversation: conversation.clone(),
            })
            .await
            .map_err(fail)?
        {
            LiveResult::MailConversation(view) => Ok((conversation, view)),
            _ => Err("the conversation could not be read".into()),
        }
    }

    async fn drafts(&self, names: &MailNames) -> Outcome {
        let LiveResult::MailDrafts(drafts) = self
            .account
            .read(LiveQuery::MailDrafts)
            .await
            .map_err(fail)?
        else {
            return Err("the drafts could not be read".into());
        };
        let mut out = String::from("# Drafts\n");
        if drafts.is_empty() {
            out.push_str("\nNothing here.\n");
        }
        for d in &drafts {
            out.push_str(&draft_line(d, names));
        }
        Ok(out)
    }

    /// The signature of the mailbox `mailbox`, if the user has one for it.
    async fn signature(&self, mailbox: &str) -> Result<Option<Value>, String> {
        match self
            .account
            .read(LiveQuery::MailSettings)
            .await
            .map_err(fail)?
        {
            LiveResult::MailSettings(MailSettings { signatures, .. }) => Ok(signatures
                .into_iter()
                .find(|s| s.mailbox == mailbox)
                .map(|s| s.body)),
            _ => Err("Mail's settings could not be read".into()),
        }
    }

    /// Sends mail, and waits for Mail to take it.
    async fn send(&self, mail: &Composed) -> Outcome {
        let id = self.account.send_mail(None, mail).await.map_err(fail)?;
        self.settled(&id).await?;
        Ok(format!("Sent {:?}: item {id}.", mail.subject))
    }
}

// --- Mail's logic, as the app has it ---

/// The conversation of an item: its `conversation`, or itself when it is the first.
fn conversation_of(id: &str, body: &Value) -> String {
    body.get("conversation")
        .and_then(Value::as_str)
        .unwrap_or(id)
        .to_owned()
}

fn found<'v>(view: &'v MailConversationView, id: &str) -> Result<&'v MailItemView, String> {
    view.items
        .iter()
        .find(|i| i.id == id.trim())
        .ok_or_else(|| format!("there is no mail {id} that you can read"))
}

/// The principals that are the user: themself and the audiences of their mailboxes.
fn mine(nav: &MailNavigation, names: &MailNames) -> BTreeSet<String> {
    nav.mailboxes
        .iter()
        .map(|m| m.audience.clone())
        .chain([names.people.me.clone()])
        .collect()
}

/// The user's mailboxes that a conversation is in: sent from, or addressed to.
fn in_conversation<'n>(nav: &'n MailNavigation, items: &[MailItemView]) -> Vec<&'n MailboxEntry> {
    nav.mailboxes
        .iter()
        .filter(|m| {
            items.iter().any(|i| {
                i.from == m.audience
                    || i.to.contains(&m.audience)
                    || i.cc.contains(&m.audience)
                    || i.bcc.contains(&m.audience)
            })
        })
        .collect()
}

/// The mailbox a conversation reached the user through: their own if it is in it, else the
/// first of theirs that is, else their own.
fn reached_through<'n>(
    nav: &'n MailNavigation,
    names: &MailNames,
    items: &[MailItemView],
) -> Result<&'n MailboxEntry, String> {
    let me = &names.people.me;
    let mentions_me = items
        .iter()
        .any(|i| &i.from == me || i.author == *me || i.to.contains(me) || i.cc.contains(me));
    let within = in_conversation(nav, items);
    let own = nav.mailboxes.iter().find(|m| m.own);
    let chosen = if mentions_me || within.iter().any(|m| m.own) {
        own.or_else(|| within.first().copied())
    } else {
        within.first().copied().or(own)
    };
    chosen.ok_or_else(|| "you have no mailbox yet".into())
}

/// The mail that answers `item`: to its sender, or to all on it, without the user (decision
/// 0069, as the app does it). Mail from outside that asks for its answers elsewhere (its
/// `Reply-To`) is answered there.
fn reply_to(item: &MailItemView, all: bool, mine: &BTreeSet<String>) -> Composed {
    let others = |ids: &[String]| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            if !mine.contains(id) && !out.contains(id) {
                out.push(id.clone());
            }
        }
        out
    };
    let sent_by_me = mine.contains(&item.from);
    let to = if sent_by_me {
        item.to.clone()
    } else {
        let mut asked: Vec<String> = item
            .outside
            .iter()
            .flat_map(|o| o.answer_to.iter().map(|a| a.address.clone()))
            .collect();
        if asked.is_empty() {
            asked.push(item.from.clone());
        }
        if all {
            asked.extend(item.to.iter().cloned());
        }
        let to = others(&asked);
        if to.is_empty() {
            vec![item.from.clone()]
        } else {
            to
        }
    };
    Composed {
        to,
        cc: if all { others(&item.cc) } else { Vec::new() },
        subject: prefixed("Re:", &item.subject),
        reply_to: Some(item.id.clone()),
        ..Composed::default()
    }
}

/// "Re: Q4 roadmap", not "Re: Re: Q4 roadmap".
fn prefixed(prefix: &str, subject: &str) -> String {
    if subject.to_lowercase().starts_with(&prefix.to_lowercase()) {
        subject.to_owned()
    } else {
        format!("{prefix} {subject}")
    }
}

fn options(o: Options) -> Result<Composed, String> {
    let importance = match o.importance.as_deref().map(str::trim) {
        None | Some("normal") => None,
        Some(i @ ("high" | "low")) => Some(i.to_owned()),
        Some(other) => return Err(format!("{other:?} is not `high`, `normal` or `low`")),
    };
    Ok(Composed {
        importance,
        respond_by: o.respond_by,
        approval: o.ask_approval,
        ..Composed::default()
    })
}

/// Adds `more`'s blocks to the end of `doc`, after an empty line.
fn append(doc: &mut Value, more: &Value) {
    let Some(blocks) = more.get("content").and_then(Value::as_array) else {
        return;
    };
    if let Some(content) = doc.get_mut("content").and_then(Value::as_array_mut) {
        if !content.is_empty() {
            content.push(json!({ "type": "paragraph" }));
        }
        content.extend(blocks.iter().cloned());
    }
}

/// The mailbox `name` names among the user's, or their own.
fn mailbox_named<'n>(
    nav: &'n MailNavigation,
    names: &MailNames,
    name: Option<&str>,
) -> Result<&'n MailboxEntry, String> {
    let Some(wanted) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return nav
            .mailboxes
            .iter()
            .find(|m| m.own)
            .ok_or_else(|| "you have no mailbox yet".into());
    };
    let address = wanted.strip_suffix('@').unwrap_or(wanted);
    nav.mailboxes
        .iter()
        .find(|m| {
            m.id == wanted
                || m.audience == wanted
                || m.address
                    .as_deref()
                    .is_some_and(|a| a.eq_ignore_ascii_case(address))
                || m.user
                    .as_deref()
                    .is_some_and(|u| names.people.name(u).eq_ignore_ascii_case(wanted))
                || m.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(wanted))
        })
        .ok_or_else(|| format!("no mailbox of yours called {wanted:?}; `mailboxes` lists them"))
}

/// The list `name` names.
fn folder_named(nav: &MailNavigation, name: &str) -> Result<MailFolder, String> {
    Ok(match name.to_lowercase().as_str() {
        "inbox" => MailFolder::Inbox,
        "sent" => MailFolder::Sent,
        "archive" => MailFolder::Archive,
        "trash" => MailFolder::Trash,
        "starred" => MailFolder::Starred,
        _ => {
            if let Some(f) = nav
                .folders
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(name))
            {
                MailFolder::Folder { id: f.id.clone() }
            } else if let Some(l) = nav
                .labels
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(name))
            {
                MailFolder::Label { id: l.id.clone() }
            } else {
                return Err(format!(
                    "no list called {name:?}: use inbox, sent, archive, trash, starred, drafts, or a folder or label from `mailboxes`"
                ));
            }
        }
    })
}

fn label_names(nav: &MailNavigation, labels: &[String]) -> String {
    labels
        .iter()
        .map(|id| {
            nav.labels
                .iter()
                .find(|l| &l.id == id)
                .map_or_else(|| id.clone(), |l| l.name.clone())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// --- Formatting ---

fn row_line(row: &MailRow, names: &MailNames, nav: &MailNavigation, sent: bool) -> String {
    let who = if sent {
        format!("to {}", names.names(&row.to))
    } else {
        names.name(&row.from)
    };
    let mut out = format!(
        "- conversation {} · {who} · {:?} · {}",
        row.conversation, row.subject, row.at
    );
    if row.count > 1 {
        let _ = write!(out, " · {} items", row.count);
    }
    let mut marks = Vec::new();
    if row.unread {
        marks.push("unread".to_owned());
    }
    if row.starred {
        marks.push("starred".to_owned());
    }
    if let Some(importance) = &row.importance {
        marks.push(format!("{importance} importance"));
    }
    if row.awaiting_decision {
        marks.push("awaiting your decision".to_owned());
    }
    if let Some(by) = &row.waiting_on_me {
        marks.push(format!("waiting on you, by {by}"));
    }
    if let Some(by) = &row.waiting_on_others {
        marks.push(format!("waiting on others, by {by}"));
    }
    if let Some(ticket) = &row.ticket {
        marks.push(format!(
            "ticket {} · {} · {} priority",
            number(ticket),
            status_words(&ticket.status),
            ticket.priority
        ));
    }
    if let Some(claim) = &row.claim {
        if row.ticket.is_some() {
            marks.push(format!("assigned to {}", names.name(&claim.by)));
        } else {
            let done = if claim.done { ", done" } else { "" };
            marks.push(format!("claimed by {}{done}", names.name(&claim.by)));
        }
    }
    if !row.labels.is_empty() {
        marks.push(format!("labels: {}", label_names(nav, &row.labels)));
    }
    if row.pending {
        marks.push("sending".to_owned());
    }
    if let Some(refused) = &row.refused {
        marks.push(format!(
            "not sent: {}",
            device::refusal(Some(&refused.refusal))
        ));
    }
    for mark in marks {
        let _ = write!(out, " · {mark}");
    }
    out.push('\n');
    if !row.snippet.is_empty() {
        let _ = writeln!(out, "  {}", row.snippet.replace('\n', " "));
    }
    out
}

fn draft_line(d: &MailDraftView, names: &MailNames) -> String {
    let to = names.names(&d.mail.to);
    let mut out = format!(
        "- draft {} · {:?} · to {}",
        d.id,
        d.mail.subject,
        if to.is_empty() { "nobody yet" } else { &to }
    );
    if let Some(at) = &d.send_at {
        let _ = write!(out, " · sends at {at}");
    }
    let _ = writeln!(out, " · saved {}", d.saved_at);
    out
}

/// A ticket's number as people say it: `SUPPORT-318`.
fn number(ticket: &MailTicket) -> String {
    format!("{}-{}", ticket.key, ticket.number)
}

/// A ticket's status in words.
fn status_words(status: &str) -> &str {
    match status {
        "waiting" => "waiting on the customer",
        other => other,
    }
}

/// A ticket, in a line: its number, mailbox, status, priority and assignee.
fn ticket_line(ticket: &MailTicket, names: &MailNames, nav: &MailNavigation) -> String {
    let mailbox = nav
        .mailboxes
        .iter()
        .find(|m| m.id == ticket.mailbox)
        .map_or_else(|| ticket.mailbox.clone(), |m| names.mailbox(m));
    let pending = if ticket.pending { " (sending)" } else { "" };
    let mut line = format!(
        "Ticket {} in {mailbox}: {}, {} priority{pending}.",
        number(ticket),
        status_words(&ticket.status),
        ticket.priority
    );
    if !ticket.issues.is_empty() {
        let issues: Vec<String> = ticket
            .issues
            .iter()
            .map(|i| format!("{} ({}) {}", i.key, i.status, i.title))
            .collect();
        let _ = write!(line, " Reports {}.", issues.join("; "));
    }
    line
}

/// The conversation's ticket: in `mailbox` if named, else its only one.
fn ticket_in<'v>(
    view: &'v MailConversationView,
    nav: &MailNavigation,
    names: &MailNames,
    mailbox: Option<&str>,
) -> Result<&'v MailTicket, String> {
    let tickets = view
        .items
        .first()
        .map(|i| i.tickets.as_slice())
        .unwrap_or_default();
    if let Some(name) = mailbox {
        let wanted = mailbox_named(nav, names, Some(name))?;
        return tickets
            .iter()
            .find(|t| t.mailbox == wanted.id)
            .ok_or_else(|| {
                format!(
                    "this conversation is not a ticket in {}",
                    names.mailbox(wanted)
                )
            });
    }
    match tickets {
        [one] => Ok(one),
        [] => Err("this conversation is not a ticket".into()),
        _ => Err("it is a ticket in more than one mailbox; name one".into()),
    }
}

/// One item: a heading line, what it is about, then its Markdown.
fn item_text(
    item: &MailItemView,
    first: &MailItemView,
    names: &MailNames,
    nav: &MailNavigation,
) -> String {
    let mut out = format!(
        "### {} · {} · id {}",
        names.name(&item.from),
        item.at,
        item.id
    );
    if item.author != item.from && !item.author.is_empty() {
        let _ = write!(out, " · written by {}", names.name(&item.author));
    }
    if !item.read {
        out.push_str(" · unread");
    }
    if item.starred {
        out.push_str(" · starred");
    }
    if item.pending {
        out.push_str(" · sending");
    }
    if item.note {
        out.push_str(" · internal note, never sent");
    }
    match item.auto.as_deref() {
        Some("away") => out.push_str(" · an automatic out-of-office reply"),
        Some("forwarded") => out.push_str(" · forwarded automatically"),
        _ => {}
    }
    out.push('\n');
    let _ = writeln!(out, "To: {}", names.names(&item.to));
    if !item.cc.is_empty() {
        let _ = writeln!(out, "Cc: {}", names.names(&item.cc));
    }
    if !item.bcc.is_empty() {
        let _ = writeln!(out, "Bcc: {}", names.names(&item.bcc));
    }
    if item.subject != first.subject {
        let _ = writeln!(out, "Subject: {}", item.subject);
    }
    if let Some(importance) = &item.importance {
        let _ = writeln!(out, "Importance: {importance}");
    }
    if let Some(by) = &item.respond_by {
        let _ = writeln!(out, "Respond by: {by}");
    }
    if let Some(forwarded) = &item.forwarded {
        let _ = writeln!(out, "Forwards item {forwarded}");
    }
    if item.approval {
        let decided: Vec<String> = item
            .decisions
            .iter()
            .map(|d| {
                let pending = if d.pending { " (sending)" } else { "" };
                format!("{} {}{pending}", names.name(&d.by), d.decision)
            })
            .collect();
        if decided.is_empty() {
            out.push_str("Asks for approval: no answers yet; `decide_mail` answers.\n");
        } else {
            let _ = writeln!(out, "Asks for approval: {}", decided.join(", "));
        }
    }
    if !item.labels.is_empty() {
        let _ = writeln!(out, "Labels: {}", label_names(nav, &item.labels));
    }
    if !item.receipts.is_empty() {
        let read: Vec<String> = item
            .receipts
            .iter()
            .map(|r| format!("{} at {}", names.name(&r.reader), r.at))
            .collect();
        let _ = writeln!(out, "Opened by: {}", read.join(", "));
    }
    out.push('\n');
    if let Some(body) = &item.body {
        out.push_str(&markdown::to_markdown(body, &|id| Some(names.name(id))));
        out.push('\n');
    }
    if let Some(refused) = &item.refused {
        let _ = writeln!(
            out,
            "\nNot sent: {}",
            device::refusal(Some(&refused.refusal))
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(from: &str, to: &[&str], cc: &[&str]) -> MailItemView {
        serde_json::from_value(json!({
            "id": "i", "conversation": "i", "author": from, "from": from, "to": to, "cc": cc,
            "bcc": [], "subject": "Plans", "at": "2026-11-17T09:00:00Z", "approval": false,
            "decisions": [], "claims": [], "tickets": [], "note": false, "read": true, "starred": false, "labels": [],
            "filed": [], "receipts": [], "pending": false, "attachments": [],
            "delivery": [],
        }))
        .unwrap()
    }

    fn me() -> BTreeSet<String> {
        ["me".to_owned(), "my-box".to_owned()].into()
    }

    #[test]
    fn a_reply_goes_to_the_sender_or_to_all_but_the_user() {
        let mail = item("ann", &["my-box", "bob"], &["cy", "me"]);
        let one = reply_to(&mail, false, &me());
        assert_eq!(one.to, ["ann"]);
        assert!(one.cc.is_empty());
        assert_eq!(one.subject, "Re: Plans");
        assert_eq!(one.reply_to.as_deref(), Some("i"));

        let all = reply_to(&mail, true, &me());
        assert_eq!(all.to, ["ann", "bob"]);
        assert_eq!(all.cc, ["cy"]);
    }

    #[test]
    fn a_reply_to_what_the_user_sent_goes_to_its_recipients() {
        let mail = item("my-box", &["ann", "bob"], &[]);
        assert_eq!(reply_to(&mail, false, &me()).to, ["ann", "bob"]);
    }

    #[test]
    fn a_subject_is_prefixed_once() {
        assert_eq!(prefixed("Re:", "Plans"), "Re: Plans");
        assert_eq!(prefixed("Re:", "RE: Plans"), "RE: Plans");
        assert_eq!(prefixed("Fwd:", "Re: Plans"), "Fwd: Re: Plans");
    }

    #[test]
    fn a_signature_follows_the_words() {
        let mut doc = json!({ "type": "doc", "content": [{ "type": "paragraph" }] });
        append(
            &mut doc,
            &json!({ "type": "doc", "content": [{ "type": "heading" }] }),
        );
        assert_eq!(doc["content"].as_array().map(Vec::len), Some(3));
        let mut empty = json!({ "type": "doc", "content": [] });
        append(
            &mut empty,
            &json!({ "type": "doc", "content": [{ "type": "heading" }] }),
        );
        assert_eq!(empty["content"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn importance_is_high_normal_or_low() {
        let o = |i: &str| {
            options(Options {
                importance: Some(i.into()),
                ..Options::default()
            })
        };
        assert_eq!(o("high").unwrap().importance.as_deref(), Some("high"));
        assert_eq!(o("normal").unwrap().importance, None);
        assert!(o("urgent").is_err());
    }
}
