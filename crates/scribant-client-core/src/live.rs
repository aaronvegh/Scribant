//! Live queries (spec 9.2): the UI subscribes to a query on an account, and the core sends a
//! new result whenever the data behind it changes.
//!
//! A query runs against the local store, with the user's pending changes shown, as the
//! one-off reads do. Each change the engine raises marks the topics it touches. After a short
//! pause, which gathers a burst of changes into one pass, every query on a marked topic runs
//! again. Only a result that differs from the last one sent becomes a [`Change::Live`].
//!
//! Queries that need the server, such as grants and search, are not live: they are asked for
//! when needed.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use scribant_model::{ObjectId, builtin};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::browser::{DocsListing, DocsNavigation, DocsPlace};
use crate::chat::{ConversationView, KeptMessage, SavedMessages, ThreadView};
use crate::client::Account;
use crate::conversations::ConversationList;
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::home::HomeOverview;
use crate::issues::{IssueFilter, IssueListView, IssueView, IssuesNavigation};
use crate::mail::{
    MailConversationView, MailDraftView, MailFolder, MailList, MailNavigation, MailSettings,
};
use crate::touched::{Area, Touched};
use crate::view::{
    AccountView, AnnotationView, Change, DirectoryView, NotificationLevelView,
    NotificationSettingsView, NotificationView, ObjectView, OutboxEntryView, SavedSearchView,
    SearchQueryView, UploadView,
};

/// How many live queries one account holds at most.
pub const MAX_WATCHES: usize = 256;

/// How long the core waits after a change before running the queries again, so that a burst
/// of changes is one pass. Well inside the 50 ms budget for a sent message to show (spec 9.4).
const GATHER: Duration = Duration::from_millis(8);

/// What the UI can watch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LiveQuery {
    /// The account: its connection, cursor and counts.
    Account,
    /// The directory.
    Directory,
    /// The objects in a container.
    #[serde(rename_all = "camelCase")]
    Children {
        /// The container.
        parent: String,
        /// Whether to include objects in the trash.
        #[serde(default)]
        include_trashed: bool,
    },
    /// One object.
    Object {
        /// Its id.
        id: String,
    },
    /// The annotations on an object.
    Annotations {
        /// The object.
        object: String,
    },
    /// The outbox.
    Outbox,
    /// Uploads not yet finished.
    Uploads,
    /// The user's notifications, newest first.
    Notifications,
    /// A conversation's messages (decision 0054).
    Conversation {
        /// The channel or direct conversation.
        conversation: String,
        /// Shows at most this many of the newest messages, so that a long conversation is as
        /// quick to show as a short one; without it, every message held (decision 0089).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        newest: Option<u32>,
        /// Shows back to this message too, when it is held: one being landed on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        through: Option<String>,
    },
    /// A message and its replies.
    Thread {
        /// The message.
        message: String,
    },
    /// Chat's list of conversations, with what is unread.
    Conversations,
    /// What the user keeps for later across Chat: their reminders and saved messages
    /// (decision 0056).
    Saved,
    /// The messages pinned in a conversation, newest first.
    Pins {
        /// The channel or direct conversation.
        conversation: String,
    },
    /// Home: what needs the user, unread conversations, mail waiting on them and on others, and
    /// what they starred (decision 0078).
    Home,
    /// Mail's navigation: the user's mailboxes, folders and labels (decision 0068).
    MailNavigation,
    /// One of a mailbox's lists, by conversation.
    MailList {
        /// The mailbox.
        mailbox: String,
        /// Which list.
        folder: MailFolder,
    },
    /// The Quarantine: mail from outside held for any of the user's mailboxes, by item
    /// (decision 0100).
    MailQuarantine,
    /// A mail conversation's items; for held mail, the item's own id.
    MailConversation {
        /// The conversation: its first item's id.
        conversation: String,
    },
    /// The user's mail drafts.
    MailDrafts,
    /// What the user set up for their mail: signatures, templates, rules, out-of-office and
    /// forwarding.
    MailSettings,
    /// The user's saved searches, by name (decision 0078).
    SavedSearches,
    /// The user's recent searches, newest first.
    RecentSearches,
    /// The user's notification settings in the org: quiet hours, time zone, and whether this
    /// device is muted (decision 0078).
    NotificationSettings,
    /// The notification level the user set on a container, and the one it follows.
    NotificationLevel {
        /// The container.
        container: String,
    },
    /// Issues' navigation: the issue lists the user can see, with milestones and counts
    /// (decision 0104).
    IssuesNavigation,
    /// A list's issues that a filter chooses, newest first; every list's when none is named.
    IssueList {
        /// The list.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        list: Option<String>,
        /// Which of its issues.
        #[serde(default)]
        #[ts(optional, as = "Option<IssueFilter>")]
        filter: IssueFilter,
    },
    /// One issue, with its comments.
    Issue {
        /// The issue.
        issue: String,
    },
    /// Docs' navigation: My files and the spaces, with their folders (decision 0112).
    DocsNavigation,
    /// What a place in Docs holds: a container, or Recent, Starred or Shared with me.
    DocsListing {
        /// The place.
        place: DocsPlace,
    },
    /// Whether a place a screen shows is on the device: a channel, folder, list or object.
    /// Watching one is opening it, so the device keeps it while it is among the most recently
    /// opened (decision 0184).
    Holding {
        /// The place.
        id: String,
    },
}

/// A live query's result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum LiveResult {
    /// For [`LiveQuery::Account`].
    Account(AccountView),
    /// For [`LiveQuery::Holding`].
    Holding(crate::view::HoldingView),
    /// For [`LiveQuery::Directory`]: none until the server has sent it.
    Directory(Option<DirectoryView>),
    /// For [`LiveQuery::Children`].
    Children(Vec<ObjectView>),
    /// For [`LiveQuery::Object`]: none if it is gone or was never seen.
    Object(Option<ObjectView>),
    /// For [`LiveQuery::Annotations`].
    Annotations(Vec<AnnotationView>),
    /// For [`LiveQuery::Outbox`].
    Outbox(Vec<OutboxEntryView>),
    /// For [`LiveQuery::Uploads`].
    Uploads(Vec<UploadView>),
    /// For [`LiveQuery::Notifications`].
    Notifications(Vec<NotificationView>),
    /// For [`LiveQuery::Conversation`].
    Conversation(ConversationView),
    /// For [`LiveQuery::Thread`]. Boxed: its message makes it the largest by far.
    Thread(Box<ThreadView>),
    /// For [`LiveQuery::Conversations`].
    Conversations(ConversationList),
    /// For [`LiveQuery::Saved`].
    Saved(SavedMessages),
    /// For [`LiveQuery::Pins`].
    Pins(Vec<KeptMessage>),
    /// For [`LiveQuery::Home`].
    Home(Box<HomeOverview>),
    /// For [`LiveQuery::MailNavigation`].
    MailNavigation(MailNavigation),
    /// For [`LiveQuery::MailList`].
    MailList(MailList),
    /// For [`LiveQuery::MailConversation`].
    MailConversation(MailConversationView),
    /// For [`LiveQuery::MailQuarantine`].
    MailQuarantine(MailList),
    /// For [`LiveQuery::MailDrafts`].
    MailDrafts(Vec<MailDraftView>),
    /// For [`LiveQuery::MailSettings`].
    MailSettings(MailSettings),
    /// For [`LiveQuery::SavedSearches`].
    SavedSearches(Vec<SavedSearchView>),
    /// For [`LiveQuery::RecentSearches`].
    RecentSearches(Vec<SearchQueryView>),
    /// For [`LiveQuery::NotificationSettings`].
    NotificationSettings(NotificationSettingsView),
    /// For [`LiveQuery::NotificationLevel`].
    NotificationLevel(NotificationLevelView),
    /// For [`LiveQuery::IssuesNavigation`].
    IssuesNavigation(IssuesNavigation),
    /// For [`LiveQuery::IssueList`].
    IssueList(IssueListView),
    /// For [`LiveQuery::Issue`]: none if the device does not hold it. Boxed: it is large.
    Issue(Option<Box<IssueView>>),
    /// For [`LiveQuery::DocsNavigation`].
    DocsNavigation(DocsNavigation),
    /// For [`LiveQuery::DocsListing`].
    DocsListing(DocsListing),
}

/// A watch just made: its id, for the changes and for `unwatch`, and its first result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Watched {
    /// The watch's id.
    pub id: String,
    /// The result now.
    pub result: LiveResult,
}

/// What a change can touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Topic {
    Account,
    Directory,
    Objects,
    Outbox,
    Uploads,
}

impl Topic {
    /// The topic `change` touches, if any.
    const fn of(change: &Change) -> Option<Self> {
        match change {
            Change::Account { .. } => Some(Self::Account),
            Change::Directory { .. } => Some(Self::Directory),
            Change::Objects { .. } | Change::Notified { .. } => Some(Self::Objects),
            Change::Outbox { .. } => Some(Self::Outbox),
            Change::Uploads { .. } => Some(Self::Uploads),
            _ => None,
        }
    }
}

impl LiveQuery {
    /// Whether a change to `topic` can change this query's result. Pending changes show in
    /// objects, so the outbox touches every query that shows objects.
    fn touched_by(&self, topic: Topic) -> bool {
        match self {
            Self::Account => matches!(topic, Topic::Account | Topic::Outbox),
            // Whether it is here hangs on what is held, on the connection, and on its name.
            Self::Holding { .. } => {
                matches!(topic, Topic::Account | Topic::Objects | Topic::Directory)
            }
            Self::Directory => topic == Topic::Directory,
            Self::Children { .. }
            | Self::Object { .. }
            | Self::Annotations { .. }
            | Self::Notifications
            | Self::Conversations
            | Self::NotificationLevel { .. }
            | Self::IssuesNavigation
            | Self::IssueList { .. }
            | Self::DocsNavigation
            | Self::DocsListing { .. } => matches!(topic, Topic::Objects | Topic::Outbox),
            // What they show of a file attached while it uploads is in the uploads.
            Self::Conversation { .. }
            | Self::Thread { .. }
            | Self::Saved
            | Self::Pins { .. }
            | Self::Issue { .. } => {
                matches!(topic, Topic::Objects | Topic::Outbox | Topic::Uploads)
            }
            Self::MailConversation { .. } | Self::MailDrafts => matches!(
                topic,
                Topic::Objects | Topic::Outbox | Topic::Uploads | Topic::Directory
            ),
            // Which mailboxes are the user's is in the directory; so is the org root, which
            // holds the searches.
            Self::Home
            | Self::MailNavigation
            | Self::MailList { .. }
            | Self::MailQuarantine
            | Self::MailSettings
            | Self::SavedSearches
            | Self::RecentSearches
            | Self::NotificationSettings => {
                matches!(topic, Topic::Objects | Topic::Outbox | Topic::Directory)
            }
            // An entry waiting for a file says so.
            Self::Outbox => matches!(topic, Topic::Outbox | Topic::Uploads),
            Self::Uploads => topic == Topic::Uploads,
        }
    }

    /// Whether a change to objects or the outbox that touched `touched` can change this
    /// query's result: it read what was touched. `object` is the one the query names.
    fn affected(&self, touched: &Touched, object: Option<ObjectId>) -> bool {
        use Area::{Chat, Docs, Files, Issues, Mail, Notifications, Other};
        match self {
            // A conversation's messages, their replies and what is kept on them, the mentions
            // in them, and the files they attach, which are kept apart from them.
            Self::Conversation { .. } | Self::Pins { .. } => {
                touched.any(&[Files, Other])
                    || object.is_some_and(|c| touched.within(c, &[Chat, Notifications]))
            }
            // Also its conversation's read mark, which is not inside it.
            Self::Thread { .. } => touched.any(&[Chat, Notifications, Files, Other]),
            Self::Saved => touched.any(&[Chat, Files, Other]),
            Self::Conversations => touched.any(&[Chat, Notifications, Other]),
            // Mail shows the issues a ticket names.
            Self::MailNavigation
            | Self::MailList { .. }
            | Self::MailQuarantine
            | Self::MailConversation { .. }
            | Self::MailDrafts
            | Self::MailSettings => touched.any(&[Mail, Issues, Files, Other]),
            Self::IssuesNavigation | Self::IssueList { .. } => touched.any(&[Issues, Other]),
            // An issue shows the mail it was reported from.
            Self::Issue { .. } => touched.any(&[Issues, Mail, Files, Other]),
            Self::DocsNavigation | Self::DocsListing { .. } => touched.any(&[Docs, Files, Other]),
            // What is kept on the org root and the containers above one.
            Self::SavedSearches
            | Self::RecentSearches
            | Self::NotificationSettings
            | Self::NotificationLevel { .. } => touched.any(&[Other]),
            // Home shows every app; the notifications, any object notified; the rest, any
            // object.
            Self::Home
            | Self::Notifications
            | Self::Children { .. }
            | Self::Object { .. }
            | Self::Annotations { .. }
            | Self::Account
            | Self::Holding { .. }
            | Self::Directory
            | Self::Outbox
            | Self::Uploads => true,
        }
    }

    /// The query with its ids checked, ready to run.
    fn checked(self) -> Result<Checked> {
        let id = |s: &str| -> Result<ObjectId> {
            s.parse()
                .map_err(|_| ClientError::NotAllowed(format!("{s:?} is not an object id")))
        };
        Ok(match &self {
            Self::Children { parent, .. } => Checked {
                object: Some(id(parent)?),
                query: self,
            },
            Self::Object { id: object }
            | Self::Annotations { object }
            | Self::Conversation {
                conversation: object,
                ..
            }
            | Self::Thread { message: object }
            | Self::Pins {
                conversation: object,
            }
            | Self::MailList {
                mailbox: object, ..
            }
            | Self::MailConversation {
                conversation: object,
            }
            | Self::NotificationLevel { container: object }
            | Self::Issue { issue: object }
            | Self::Holding { id: object }
            | Self::IssueList {
                list: Some(object), ..
            } => Checked {
                object: Some(id(object)?),
                query: self,
            },
            _ => Checked {
                object: None,
                query: self,
            },
        })
    }
}

/// A query whose id, if it names an object, has been parsed.
#[derive(Debug, Clone)]
struct Checked {
    query: LiveQuery,
    object: Option<ObjectId>,
}

impl Checked {
    /// The place a screen watching this query shows, which watching it opens: a conversation,
    /// a thread, a folder, an issue list or an issue, or one asked about with
    /// [`LiveQuery::Holding`] (decision 0184).
    fn opens(&self) -> Option<ObjectId> {
        match &self.query {
            LiveQuery::Conversation { .. }
            | LiveQuery::Thread { .. }
            | LiveQuery::Issue { .. }
            | LiveQuery::IssueList { .. }
            | LiveQuery::Holding { .. } => self.object,
            LiveQuery::DocsListing {
                place: DocsPlace::Folder { id },
            } => id.parse().ok(),
            _ => None,
        }
    }

    /// Whether a change to `topic` that touched `touched` can change the result.
    fn wakes(&self, topic: Topic, touched: &Touched) -> bool {
        self.query.touched_by(topic)
            && (!matches!(topic, Topic::Objects | Topic::Outbox)
                || self.query.affected(touched, self.object))
    }
}

#[derive(Debug)]
struct Watch {
    query: Checked,
    last: LiveResult,
}

/// An account's live queries.
#[derive(Debug, Default)]
pub(crate) struct Registry {
    next: u64,
    watches: BTreeMap<String, Watch>,
    /// Topics changed since the last pass.
    dirty: Vec<Topic>,
    /// What the changes to objects and the outbox since the last pass touched.
    touched: Touched,
}

impl Registry {
    /// Notes that `change` happened, having touched what the client cannot say: anything,
    /// or for notifications arriving, the notifications. Returns whether a pass is needed.
    pub(crate) fn mark(&mut self, change: &Change) -> bool {
        let touched = match change {
            Change::Notified { .. } => Touched::area(Area::Notifications),
            _ => Touched::everything(),
        };
        self.mark_touching(change, touched)
    }

    /// Notes that `change` happened, having touched `touched`. Returns whether a pass is
    /// needed.
    pub(crate) fn mark_touching(&mut self, change: &Change, touched: Touched) -> bool {
        let Some(topic) = Topic::of(change) else {
            return false;
        };
        if !self
            .watches
            .values()
            .any(|w| w.query.wakes(topic, &touched))
        {
            return false;
        }
        if !self.dirty.contains(&topic) {
            self.dirty.push(topic);
        }
        if matches!(topic, Topic::Objects | Topic::Outbox) {
            self.touched.merge(touched);
        }
        true
    }

    /// The watches the changes since the last pass woke, which this pass runs.
    fn due(&mut self) -> Vec<(String, Checked)> {
        let dirty = std::mem::take(&mut self.dirty);
        let touched = std::mem::take(&mut self.touched);
        self.watches
            .iter()
            .filter(|(_, w)| dirty.iter().any(|t| w.query.wakes(*t, &touched)))
            .map(|(id, w)| (id.clone(), w.query.clone()))
            .collect()
    }
}

/// The object `query` is about. A direct conversation chosen here that the people already had
/// is theirs (spec 8.2).
fn object_of(shared: &Shared, query: &Checked) -> Result<ObjectId> {
    let id = query
        .object
        .ok_or_else(|| ClientError::Protocol("a live query lost its object".into()))?;
    shared.with_store(|s| s.moved_to(id))
}

/// Runs `query` now.
fn evaluate(shared: &Shared, query: &Checked) -> Result<LiveResult> {
    let user = shared.record()?.user;
    let object = || object_of(shared, query);
    Ok(match &query.query {
        LiveQuery::Account => LiveResult::Account(shared.view()?),
        LiveQuery::Holding { .. } => LiveResult::Holding(shared.holding(object()?)?),
        LiveQuery::Directory => LiveResult::Directory(shared.with_store(|s| s.directory())?),
        LiveQuery::Children {
            include_trashed, ..
        } => {
            let parent = object()?;
            LiveResult::Children(
                shared.with_store(|s| s.children_view(parent, user, *include_trashed))?,
            )
        }
        LiveQuery::Object { .. } => {
            let id = object()?;
            LiveResult::Object(shared.with_store(|s| s.object_view(id, user))?)
        }
        LiveQuery::Annotations { .. } => {
            let id = object()?;
            LiveResult::Annotations(shared.with_store(|s| s.annotations_view(id, user))?)
        }
        LiveQuery::Outbox => LiveResult::Outbox(shared.with_store(|s| s.outbox_view())?),
        LiveQuery::Uploads => LiveResult::Uploads(shared.with_store(|s| s.uploads_view())?),
        LiveQuery::Notifications => LiveResult::Notifications(notifications(shared)?),
        LiveQuery::Conversation {
            newest, through, ..
        } => {
            let id = object()?;
            // A message landed on that is not an id simply widens nothing.
            let through = through.as_deref().and_then(|t| t.parse().ok());
            let newest = newest.map(|n| usize::try_from(n).unwrap_or(usize::MAX));
            LiveResult::Conversation(
                shared.with_store(|s| s.conversation_window(id, user, newest, through))?,
            )
        }
        LiveQuery::Thread { .. } => {
            let id = object()?;
            LiveResult::Thread(Box::new(shared.with_store(|s| s.thread_view(id, user))?))
        }
        LiveQuery::Conversations => {
            LiveResult::Conversations(shared.with_store(|s| s.conversation_list(user))?)
        }
        LiveQuery::Saved => LiveResult::Saved(shared.with_store(|s| s.saved_messages(user))?),
        LiveQuery::Pins { .. } => {
            let id = object()?;
            LiveResult::Pins(shared.with_store(|s| s.pinned_messages(id, user))?)
        }
        LiveQuery::Home => {
            LiveResult::Home(Box::new(shared.with_store(|s| s.home_overview(user))?))
        }
        LiveQuery::MailNavigation => {
            LiveResult::MailNavigation(shared.with_store(|s| s.mail_navigation(user))?)
        }
        LiveQuery::MailList { folder, .. } => {
            let mailbox = object()?;
            LiveResult::MailList(shared.with_store(|s| s.mail_list(user, mailbox, folder))?)
        }
        LiveQuery::MailConversation { .. } => {
            let conversation = object()?;
            LiveResult::MailConversation(
                shared.with_store(|s| s.mail_conversation(user, conversation))?,
            )
        }
        LiveQuery::MailQuarantine => {
            LiveResult::MailQuarantine(shared.with_store(|s| s.mail_quarantine(user))?)
        }
        LiveQuery::MailDrafts => {
            LiveResult::MailDrafts(shared.with_store(|s| s.mail_drafts(user))?)
        }
        LiveQuery::MailSettings => {
            LiveResult::MailSettings(shared.with_store(|s| s.mail_settings(user))?)
        }
        LiveQuery::SavedSearches => LiveResult::SavedSearches(crate::search::saved(shared)?),
        LiveQuery::RecentSearches => LiveResult::RecentSearches(crate::search::recent(shared)?),
        LiveQuery::NotificationSettings => {
            LiveResult::NotificationSettings(crate::notifications::settings_view(shared)?)
        }
        LiveQuery::NotificationLevel { .. } => {
            LiveResult::NotificationLevel(crate::notifications::level_view(shared, object()?)?)
        }
        LiveQuery::IssuesNavigation => {
            LiveResult::IssuesNavigation(shared.with_store(|s| s.issues_navigation(user))?)
        }
        LiveQuery::IssueList { filter, .. } => {
            let list = query.object;
            LiveResult::IssueList(shared.with_store(|s| s.issue_list(user, list, filter))?)
        }
        LiveQuery::Issue { .. } => {
            let id = object()?;
            LiveResult::Issue(shared.with_store(|s| s.issue_view(user, id))?.map(Box::new))
        }
        LiveQuery::DocsNavigation => {
            LiveResult::DocsNavigation(shared.with_store(|s| s.docs_navigation(user))?)
        }
        LiveQuery::DocsListing { place } => LiveResult::DocsListing(
            shared.with_store(|s| s.docs_listing_with(user, place, &shared.shared_with_me()))?,
        ),
    })
}

/// The user's notifications, newest first, with their changes not yet final shown.
pub(crate) fn notifications(shared: &Shared) -> Result<Vec<NotificationView>> {
    let user = shared.record()?.user;
    let kind = builtin::notification();
    let held = shared.with_store(|s| s.annotations_of_kind(kind.as_str()))?;
    let mut objects: Vec<ObjectId> = held.iter().map(|a| a.object).collect();
    objects.sort_unstable();
    objects.dedup();
    let mut shown = Vec::new();
    for object in objects {
        // A notification about what was deleted has nothing left to see, and stays out of the
        // count: the server refuses any mark on it, so it could never be marked read.
        let gone = shared
            .with_store(|s| s.object(object))?
            .is_some_and(|o| o.state != scribant_model::State::Live);
        if gone {
            continue;
        }
        for a in shared.with_store(|s| s.annotations_view(object, user))? {
            if a.kind == kind.as_str() && a.holder == Some(user.to_string()) {
                shown.push(crate::notifications::view(object, &a));
            }
        }
    }
    shown.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(shown)
}

/// A watch's number, from its id: `w12` is 12.
fn watch_number(id: &str) -> u64 {
    id.strip_prefix('w')
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Runs the live queries whenever changes mark them, for as long as the account runs.
pub(crate) async fn run(shared: Rc<Shared>) {
    loop {
        shared.live_wake().notified().await;
        tokio::time::sleep(GATHER).await;
        pass(&shared).await;
    }
}

/// Runs every query on a changed topic, and sends the results that differ. It gives way
/// after each query, so that what the person asks for meanwhile, such as a conversation they
/// have just opened, waits for one query rather than all of them (spec 9.4).
async fn pass(shared: &Shared) {
    let mut due = shared.live().borrow_mut().due();
    // The newest watches first: what the person has just opened, such as the conversation
    // they are sending in, before what has been open all along (decision 0089).
    due.sort_by_key(|(id, _)| std::cmp::Reverse(watch_number(id)));
    for (id, query) in due {
        let result = match evaluate(shared, &query) {
            Ok(result) => result,
            Err(ClientError::NoAccount) => return,
            Err(error) => {
                tracing::warn!(account = %shared.id(), watch = %id, %error, "a live query failed");
                continue;
            }
        };
        let changed = {
            let mut registry = shared.live().borrow_mut();
            match registry.watches.get_mut(&id) {
                // Unwatched while it ran.
                None => false,
                Some(watch) if watch.last == result => false,
                Some(watch) => {
                    watch.last = result.clone();
                    true
                }
            }
        };
        if changed {
            shared.changed(Change::Live {
                account: shared.id().to_owned(),
                watch: id,
                result,
            });
        }
        tokio::task::yield_now().await;
    }
}

impl Account {
    /// Starts a live query, and returns its id and its result now. Each later change to the
    /// result arrives as a [`Change::Live`] naming the id, until [`Account::unwatch`].
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if an id in the query is not valid, or the account already
    /// holds [`MAX_WATCHES`] live queries; or if the store cannot be read.
    pub async fn watch(&self, query: LiveQuery) -> Result<Watched> {
        let query = query.checked()?;
        self.handle
            .call(move |shared| {
                if shared.live().borrow().watches.len() >= MAX_WATCHES {
                    return Err(ClientError::NotAllowed(format!(
                        "an account holds at most {MAX_WATCHES} live queries"
                    )));
                }
                // Watching a place is opening it (decision 0184).
                if let Some(id) = query.opens() {
                    shared.opened(id)?;
                }
                // Shared with me is the server's, asked again each time it is shown.
                if let LiveQuery::DocsListing {
                    place: DocsPlace::Shared,
                } = &query.query
                {
                    shared.refresh_shared_with_me();
                }
                let result = evaluate(shared, &query).inspect_err(|error| {
                    tracing::warn!(account = %shared.id(), query = ?query.query, %error, "a live query failed");
                })?;
                let mut registry = shared.live().borrow_mut();
                registry.next += 1;
                let id = format!("w{}", registry.next);
                registry.watches.insert(
                    id.clone(),
                    Watch {
                        query,
                        last: result.clone(),
                    },
                );
                Ok(Watched { id, result })
            })
            .await
    }

    /// A query's result now, without watching it: for a client that asks rather than shows,
    /// such as the CLI's MCP server (decision 0063).
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if an id in the query is not valid; or if the store cannot
    /// be read.
    pub async fn read(&self, query: LiveQuery) -> Result<LiveResult> {
        let query = query.checked()?;
        self.handle
            .call(move |shared| evaluate(shared, &query))
            .await
    }

    /// Ends a live query. Ending one that is not running is not an error.
    ///
    /// # Errors
    /// If the account is gone.
    pub async fn unwatch(&self, id: &str) -> Result<()> {
        let id = id.to_owned();
        self.handle
            .call(move |shared| {
                shared.live().borrow_mut().watches.remove(&id);
                Ok(())
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The watches a change to objects that touched `touched` wakes, by name.
    fn woken(registry: &mut Registry, touched: Touched) -> Vec<String> {
        registry.mark_touching(
            &Change::Objects {
                account: String::new(),
            },
            touched,
        );
        let mut due: Vec<String> = registry.due().into_iter().map(|(id, _)| id).collect();
        due.sort();
        due
    }

    #[test]
    fn a_change_wakes_only_the_queries_that_read_what_it_touched() {
        let (a, b, message) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        let conversation = |c: ObjectId| LiveQuery::Conversation {
            conversation: c.to_string(),
            newest: Some(50),
            through: None,
        };
        let mut registry = Registry::default();
        for (name, query) in [
            ("a", conversation(a)),
            ("b", conversation(b)),
            (
                "b pins",
                LiveQuery::Pins {
                    conversation: b.to_string(),
                },
            ),
            ("chat", LiveQuery::Conversations),
            ("home", LiveQuery::Home),
            ("mail", LiveQuery::MailNavigation),
            ("issues", LiveQuery::IssuesNavigation),
            (
                "docs",
                LiveQuery::DocsListing {
                    place: crate::browser::DocsPlace::Recent,
                },
            ),
            ("searches", LiveQuery::SavedSearches),
            ("directory", LiveQuery::Directory),
        ] {
            let watch = Watch {
                query: query.checked().unwrap(),
                last: LiveResult::Directory(None),
            };
            registry.watches.insert(name.to_owned(), watch);
        }

        // A message in a: its conversation, Chat's list and Home, and nothing in b or the
        // other apps.
        let posted = Touched::of(&[Area::Chat], &[message, a]);
        assert_eq!(woken(&mut registry, posted), ["a", "chat", "home"]);
        // A mention of the user in it, too: the notifications, without Chat's other parts.
        let mentioned = Touched::of(&[Area::Notifications], &[message, a]);
        assert_eq!(woken(&mut registry, mentioned), ["a", "chat", "home"]);
        // Mail: Mail and Home.
        let mail = Touched::of(&[Area::Mail], &[ObjectId::generate()]);
        assert_eq!(woken(&mut registry, mail), ["home", "mail"]);
        // A file, wherever it is attached.
        let file = Touched::of(&[Area::Files], &[ObjectId::generate()]);
        assert_eq!(
            woken(&mut registry, file),
            ["a", "b", "b pins", "docs", "home", "mail"]
        );
        // Changes since the last pass add up.
        registry.mark_touching(
            &Change::Outbox {
                account: String::new(),
            },
            Touched::of(&[Area::Issues], &[]),
        );
        let posted_in_b = Touched::of(&[Area::Chat], &[b]);
        assert_eq!(
            woken(&mut registry, posted_in_b),
            ["b", "b pins", "chat", "home", "issues", "mail"]
        );
        // A space, or anything the client cannot account for: every query on objects.
        let everything = [
            "a", "b", "b pins", "chat", "docs", "home", "issues", "mail", "searches",
        ];
        let space = Touched::of(&[Area::Other], &[ObjectId::generate()]);
        assert_eq!(woken(&mut registry, space), everything);
        assert_eq!(woken(&mut registry, Touched::everything()), everything);
        // Notifications arriving, as `mark` takes them: Chat's list and Home count them.
        let notified = Touched::area(Area::Notifications);
        assert_eq!(woken(&mut registry, notified), ["chat", "home"]);
    }

    #[test]
    fn queries_rerun_only_for_the_topics_that_touch_them() {
        let children = LiveQuery::Children {
            parent: String::new(),
            include_trashed: false,
        };
        assert!(children.touched_by(Topic::Objects));
        assert!(
            children.touched_by(Topic::Outbox),
            "pending changes show in objects"
        );
        assert!(!children.touched_by(Topic::Directory));
        assert!(!children.touched_by(Topic::Uploads));
        assert!(LiveQuery::Account.touched_by(Topic::Outbox), "its counts");
        assert!(!LiveQuery::Directory.touched_by(Topic::Objects));
        assert!(LiveQuery::Uploads.touched_by(Topic::Uploads));
        assert!(!LiveQuery::Outbox.touched_by(Topic::Objects));
        let conversation = LiveQuery::Conversation {
            conversation: String::new(),
            newest: None,
            through: None,
        };
        assert!(conversation.touched_by(Topic::Objects));
        assert!(conversation.touched_by(Topic::Outbox), "pending messages");
        assert!(
            LiveQuery::Thread {
                message: String::new()
            }
            .touched_by(Topic::Outbox)
        );
        assert!(
            LiveQuery::MailNavigation.touched_by(Topic::Directory),
            "which mailboxes are the user's"
        );
        assert!(LiveQuery::MailDrafts.touched_by(Topic::Outbox));
        assert!(!LiveQuery::MailSettings.touched_by(Topic::Uploads));
        assert!(
            LiveQuery::SavedSearches.touched_by(Topic::Outbox),
            "a search just saved"
        );
        assert!(
            LiveQuery::RecentSearches.touched_by(Topic::Directory),
            "the org root"
        );
        assert!(
            LiveQuery::NotificationSettings.touched_by(Topic::Directory),
            "they are kept on the org root, which the directory names"
        );
        assert!(LiveQuery::NotificationSettings.touched_by(Topic::Outbox));
        assert!(
            [Topic::Objects, Topic::Outbox, Topic::Directory]
                .into_iter()
                .all(|t| LiveQuery::Home.touched_by(t)),
            "Home is made from Chat's list and Mail's, whose mailboxes the directory names"
        );
        assert!(!LiveQuery::Home.touched_by(Topic::Uploads));
        let level = LiveQuery::NotificationLevel {
            container: String::new(),
        };
        assert!(level.touched_by(Topic::Objects) && level.touched_by(Topic::Outbox));
        assert!(!level.touched_by(Topic::Uploads));
    }

    #[test]
    fn ids_are_checked_before_a_query_runs() {
        assert!(LiveQuery::Object { id: "nope".into() }.checked().is_err());
        assert!(LiveQuery::Outbox.checked().is_ok());
        assert!(
            LiveQuery::Thread {
                message: "nope".into()
            }
            .checked()
            .is_err()
        );
    }

    #[test]
    fn queries_read_as_the_ui_writes_them() {
        let q: LiveQuery =
            serde_json::from_str(r#"{"kind":"children","parent":"x","includeTrashed":true}"#)
                .unwrap_or(LiveQuery::Outbox);
        assert_eq!(
            q,
            LiveQuery::Children {
                parent: "x".into(),
                include_trashed: true
            }
        );
        let q: LiveQuery = serde_json::from_str(r#"{"kind":"children","parent":"x"}"#)
            .unwrap_or(LiveQuery::Outbox);
        assert!(matches!(
            q,
            LiveQuery::Children {
                include_trashed: false,
                ..
            }
        ));
    }
}
