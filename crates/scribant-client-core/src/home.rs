//! Home (spec 8.6, decisions 0078 and 0113): what needs the user, then their unread
//! conversations and mentions, the mail waiting on them and on others, their tickets and issues,
//! the documents they opened lately, and what they starred. It is built from what the device
//! already holds, Chat's, Mail's, Issues' and Docs' lists, so it works offline and changes as
//! they do. Each account has its own; the app shows the current org's, or puts them together.

use std::cmp::Reverse;

use scribant_model::PrincipalId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use ts_rs::TS;

use crate::browser::{DocsItemView, DocsPathEntry};
use crate::conversations::{ConversationEntry, ConversationList};
use crate::error::Result;
use crate::issues::IssueSummary;
use crate::mail::HomeMail;
use crate::store::LocalStore;

/// At most this many cards in "Needs you".
pub const NEEDS_YOU_MOST: usize = 3;

/// At most this many recent documents.
pub const DOCUMENTS_MOST: usize = 5;

/// An issue assigned to the user (decision 0113).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HomeIssue {
    /// The issue.
    pub issue: IssueSummary,
    /// Its list's name.
    pub list_name: String,
}

/// A document or file the user opened, made or changed lately (decision 0113).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HomeDocument {
    /// The item, as Docs lists it.
    pub item: DocsItemView,
    /// The containers it is in, outermost first.
    pub path: Vec<DocsPathEntry>,
}

/// Why something is in "Needs you", in the order the rules take them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "reason", rename_all = "camelCase")]
pub enum HomeNeed {
    /// Mail asking the user to approve or decline it.
    Approval {
        /// The conversation.
        mail: HomeMail,
    },
    /// Mail waiting on the user's reply.
    Reply {
        /// The conversation.
        mail: HomeMail,
    },
    /// A direct message or mention not yet read.
    Unread {
        /// The conversation.
        conversation: ConversationEntry,
    },
}

/// Something the user starred.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HomeStarred {
    /// A channel or direct conversation.
    Conversation {
        /// The conversation.
        conversation: ConversationEntry,
    },
    /// A mail conversation.
    Mail {
        /// The conversation.
        mail: HomeMail,
    },
}

/// Home for one account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HomeOverview {
    /// Up to three cards: approvals asked of the user, then mail waiting on them, soonest due
    /// first, then direct messages and mentions not yet read, newest first.
    pub needs_you: Vec<HomeNeed>,
    /// Conversations the user is in with messages or mentions they have not read, newest
    /// first.
    pub unread: Vec<ConversationEntry>,
    /// Mail waiting on the user's reply or decision, soonest due first; then any not due by a
    /// time, newest first.
    pub waiting_on_me: Vec<HomeMail>,
    /// Mail the user sent that waits on others, soonest due first.
    pub waiting_on_others: Vec<HomeMail>,
    /// Tickets assigned to the user and not solved (decision 0103): the most urgent first,
    /// those waiting on the customer after the rest, then the newest.
    pub tickets: Vec<HomeMail>,
    /// Issues assigned to the user and not done: the most severe first, then the most lately
    /// changed.
    pub issues: Vec<HomeIssue>,
    /// The documents and files the user opened, made or changed lately, newest first: Docs'
    /// Recent, at most [`DOCUMENTS_MOST`].
    pub documents: Vec<HomeDocument>,
    /// What the user starred, newest first.
    pub starred: Vec<HomeStarred>,
}

/// A time, for ordering; one that is not a time comes last.
fn when(text: Option<&str>) -> Option<OffsetDateTime> {
    text.and_then(|t| OffsetDateTime::parse(t, &Rfc3339).ok())
}

/// Soonest first, then those with no time; ties newest first.
fn by_due(mail: &mut [HomeMail], due: impl Fn(&HomeMail) -> Option<&str>) {
    mail.sort_by(|a, b| {
        let (da, db) = (when(due(a)), when(due(b)));
        match (da, db) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| b.item.cmp(&a.item))
    });
}

/// How soon a ticket wants attention: lower first.
fn ticket_rank(mail: &HomeMail) -> (usize, bool) {
    let Some(ticket) = &mail.ticket else {
        return (usize::MAX, true);
    };
    let priority = ["urgent", "high", "normal", "low"]
        .iter()
        .position(|p| *p == ticket.priority)
        .unwrap_or(2);
    (priority, ticket.status == "waiting")
}

/// Newest message first.
fn newest_first(entries: &mut [ConversationEntry]) {
    entries.sort_by_key(|e| Reverse(when(e.last_message_at.as_deref())));
}

/// Builds Home from Chat's list, Mail's conversations, the user's issues and their recent
/// documents.
#[must_use]
pub fn home(
    list: ConversationList,
    mail: Vec<HomeMail>,
    issues: Vec<HomeIssue>,
    documents: Vec<HomeDocument>,
) -> HomeOverview {
    let ConversationList {
        starred,
        spaces,
        direct,
        others: _,
        moved: _,
    } = list;
    let starred_conversations = starred.clone();
    let mut held: Vec<ConversationEntry> = Vec::new();
    for entry in starred
        .into_iter()
        .chain(spaces.into_iter().flat_map(|s| s.channels))
        .chain(direct)
    {
        if !held.iter().any(|h| h.id == entry.id) {
            held.push(entry);
        }
    }

    let mut unread: Vec<ConversationEntry> = held
        .iter()
        .filter(|e| e.joined && !e.archived && (e.unread > 0 || e.mentions > 0))
        .cloned()
        .collect();
    newest_first(&mut unread);

    let mut approvals: Vec<HomeMail> = mail
        .iter()
        .filter(|m| m.awaiting_decision)
        .cloned()
        .collect();
    by_due(&mut approvals, |m| m.waiting_on_me.as_deref());
    let mut replies: Vec<HomeMail> = mail
        .iter()
        .filter(|m| m.waiting_on_me.is_some() && !m.awaiting_decision)
        .cloned()
        .collect();
    by_due(&mut replies, |m| m.waiting_on_me.as_deref());
    let mut waiting_on_me: Vec<HomeMail> = mail
        .iter()
        .filter(|m| m.waiting_on_me.is_some() || m.awaiting_decision)
        .cloned()
        .collect();
    by_due(&mut waiting_on_me, |m| m.waiting_on_me.as_deref());
    let mut waiting_on_others: Vec<HomeMail> = mail
        .iter()
        .filter(|m| m.waiting_on_others.is_some())
        .cloned()
        .collect();
    by_due(&mut waiting_on_others, |m| m.waiting_on_others.as_deref());
    let mut tickets: Vec<HomeMail> = mail
        .iter()
        .filter(|m| m.ticket.is_some())
        .cloned()
        .collect();
    tickets.sort_by(|a, b| {
        ticket_rank(a)
            .cmp(&ticket_rank(b))
            .then_with(|| b.item.cmp(&a.item))
    });

    let needs_you = approvals
        .into_iter()
        .map(|mail| HomeNeed::Approval { mail })
        .chain(replies.into_iter().map(|mail| HomeNeed::Reply { mail }))
        .chain(
            unread
                .iter()
                .filter(|e| e.mentions > 0 || (e.kind == "direct" && e.unread > 0))
                .cloned()
                .map(|conversation| HomeNeed::Unread { conversation }),
        )
        .take(NEEDS_YOU_MOST)
        .collect();

    let mut stars: Vec<(Option<OffsetDateTime>, HomeStarred)> = starred_conversations
        .into_iter()
        .map(|conversation| {
            (
                when(conversation.last_message_at.as_deref()),
                HomeStarred::Conversation { conversation },
            )
        })
        .chain(
            mail.into_iter()
                .filter(|m| m.starred)
                .map(|mail| (when(Some(&mail.at)), HomeStarred::Mail { mail })),
        )
        .collect();
    stars.sort_by_key(|(at, _)| Reverse(*at));

    HomeOverview {
        needs_you,
        unread,
        waiting_on_me,
        waiting_on_others,
        tickets,
        issues,
        documents,
        starred: stars.into_iter().map(|(_, s)| s).collect(),
    }
}

impl LocalStore {
    /// Home for `user`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn home_overview(&self, user: PrincipalId) -> Result<HomeOverview> {
        Ok(home(
            self.conversation_list(user)?,
            self.home_mail(user)?,
            self.home_issues(user)?,
            self.home_documents(user, DOCUMENTS_MOST)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: &str, kind: &str, unread: u64, mentions: u64, at: &str) -> ConversationEntry {
        ConversationEntry {
            id: id.into(),
            kind: kind.into(),
            name: (kind != "direct").then(|| id.into()),
            topic: None,
            space: None,
            space_name: None,
            participants: Vec::new(),
            joined: true,
            starred: false,
            archived: false,
            unread,
            mentions,
            read_through: None,
            last_message_at: Some(at.into()),
            last: None,
            pending: false,
        }
    }

    fn mail(item: &str, on_me: Option<&str>, decision: bool) -> HomeMail {
        HomeMail {
            conversation: item.into(),
            item: item.into(),
            mailbox: "m".into(),
            from: "a".into(),
            author: "a".into(),
            subject: item.into(),
            snippet: String::new(),
            at: "2026-11-18T09:00:00Z".into(),
            unread: true,
            starred: false,
            waiting_on_me: on_me.map(str::to_owned),
            waiting_on_others: None,
            awaiting_decision: decision,
            ticket: None,
            pending: false,
        }
    }

    fn list(channels: Vec<ConversationEntry>, direct: Vec<ConversationEntry>) -> ConversationList {
        ConversationList {
            starred: Vec::new(),
            spaces: vec![crate::conversations::SpaceSection {
                id: "s".into(),
                name: "Space".into(),
                channels,
            }],
            direct,
            others: Vec::new(),
            moved: std::collections::BTreeMap::new(),
        }
    }

    fn needs(view: &HomeOverview) -> Vec<String> {
        view.needs_you
            .iter()
            .map(|n| match n {
                HomeNeed::Approval { mail } => format!("approve {}", mail.item),
                HomeNeed::Reply { mail } => format!("reply {}", mail.item),
                HomeNeed::Unread { conversation } => format!("read {}", conversation.id),
            })
            .collect()
    }

    #[test]
    fn needs_you_takes_approvals_then_replies_soonest_then_unread_and_stops_at_three() {
        let view = home(
            list(
                vec![chat("busy", "open", 4, 0, "2026-11-18T10:00:00Z")],
                vec![chat("dm", "direct", 1, 0, "2026-11-18T08:00:00Z")],
            ),
            vec![
                mail("01-later", Some("2026-11-20T09:00:00Z"), false),
                mail("02-sooner", Some("2026-11-19T09:00:00Z"), false),
                mail("03-approve", None, true),
            ],
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(
            needs(&view),
            ["approve 03-approve", "reply 02-sooner", "reply 01-later"]
        );
        // The lists are whole; Waiting on me holds approvals too, the undated last.
        let waiting: Vec<_> = view.waiting_on_me.iter().map(|m| m.item.as_str()).collect();
        assert_eq!(waiting, ["02-sooner", "01-later", "03-approve"]);
        let unread: Vec<_> = view.unread.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(unread, ["busy", "dm"], "newest first");
    }

    #[test]
    fn a_busy_channel_is_unread_but_needs_nobody_while_a_mention_or_direct_message_does() {
        let mut archived = chat("old", "open", 0, 2, "2026-11-18T11:00:00Z");
        archived.archived = true;
        let mut left = chat("left", "open", 3, 0, "2026-11-18T12:00:00Z");
        left.joined = false;
        let view = home(
            list(
                vec![
                    chat("busy", "open", 9, 0, "2026-11-18T10:00:00Z"),
                    chat("asked", "open", 1, 1, "2026-11-18T09:00:00Z"),
                    chat("read", "open", 0, 0, "2026-11-18T13:00:00Z"),
                    archived,
                    left,
                ],
                vec![chat("dm", "direct", 2, 0, "2026-11-18T08:00:00Z")],
            ),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(needs(&view), ["read asked", "read dm"]);
        let unread: Vec<_> = view.unread.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(unread, ["busy", "asked", "dm"]);
    }

    #[test]
    fn starred_conversations_and_mail_are_together_newest_first() {
        let mut channel = chat("design", "open", 0, 0, "2026-11-18T10:00:00Z");
        channel.starred = true;
        let mut older = mail("m1", None, false);
        older.starred = true;
        older.at = "2026-11-17T10:00:00Z".into();
        let mut newer = mail("m2", None, false);
        newer.starred = true;
        newer.at = "2026-11-18T11:00:00Z".into();
        let mut list = list(Vec::new(), Vec::new());
        list.starred.push(channel);
        let view = home(list, vec![older, newer], Vec::new(), Vec::new());
        let starred: Vec<_> = view
            .starred
            .iter()
            .map(|s| match s {
                HomeStarred::Conversation { conversation } => conversation.id.clone(),
                HomeStarred::Mail { mail } => mail.item.clone(),
            })
            .collect();
        assert_eq!(starred, ["m2", "design", "m1"]);
        assert!(view.needs_you.is_empty());
        assert!(view.waiting_on_me.is_empty());
        assert_eq!(when(Some("not a time")), None);
    }
}
