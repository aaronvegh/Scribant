//! Issues on this device (spec 8.11, decision 0104): the lists the user can see with their
//! milestones and counts, a list's issues as a filter chooses them, and one issue with its
//! comments, each made from what the device holds, with the user's changes not yet final shown.
//!
//! Changes go to the Issues app through the outbox (decision 0054), as Chat's and Mail's do. An
//! issue's changes to its fields made while an earlier one still waits are folded into it, so
//! that the two never conflict with each other.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use scribant_model::{Object, ObjectId, PrincipalId, builtin};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::attachments::{AttachmentView, unresolved};
use crate::chat::{Pending, pending_of};
use crate::client::{Account, parse_id};
use crate::error::{ClientError, Result};
use crate::mutation::Op;
use crate::outbox::{Entry, refusal, rfc3339};
use crate::reports::IssueReport;
use crate::store::LocalStore;
use crate::view::Refusal;

/// The Issues app.
pub const APP: &str = builtin::ISSUES_APP;

/// An issue's statuses, in the order they are shown.
pub const STATUSES: [&str; 5] = ["triage", "open", "progress", "fixed", "wontfix"];

/// The severities, least first.
pub const SEVERITIES: [&str; 4] = ["low", "medium", "high", "critical"];

/// The fields of an issue that `issue.file` and `issue.update` take.
const ISSUE_FIELDS: [&str; 7] = [
    "title",
    "description",
    "severity",
    "component",
    "milestone",
    "assignee",
    "attachments",
];

/// How many issues of a list are in each status.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueCounts {
    /// Filed and not yet triaged.
    #[ts(type = "number")]
    pub triage: u64,
    /// Triaged, not started.
    #[ts(type = "number")]
    pub open: u64,
    /// Being worked on.
    #[ts(type = "number")]
    pub progress: u64,
    /// Fixed.
    #[ts(type = "number")]
    pub fixed: u64,
    /// Closed without a fix.
    #[ts(type = "number")]
    pub wontfix: u64,
}

impl IssueCounts {
    fn add(&mut self, status: &str) {
        match status {
            "triage" => self.triage += 1,
            "open" => self.open += 1,
            "progress" => self.progress += 1,
            "fixed" => self.fixed += 1,
            _ => self.wontfix += 1,
        }
    }
}

/// A milestone of a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueMilestone {
    /// Its id.
    pub id: String,
    /// Its name, such as `Release 0.3`.
    pub name: String,
    /// When it is due, as a date (`2026-12-04`), if it has one.
    pub due: Option<String>,
    /// Whether it is closed.
    pub closed: bool,
    /// Its issues not yet fixed or closed.
    #[ts(type = "number")]
    pub open: u64,
    /// Its issues fixed or closed.
    #[ts(type = "number")]
    pub done: u64,
    /// The version the server last sent; 0 if only made here so far.
    #[ts(type = "number")]
    pub version: u64,
    /// Whether the user's change to it is not yet final.
    pub pending: bool,
}

/// A component of a list, with how many of its issues are not yet fixed or closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueComponentCount {
    /// Its name.
    pub name: String,
    /// Its issues not yet fixed or closed.
    #[ts(type = "number")]
    pub open: u64,
}

/// An issue list, as Issues' sidebar shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueListEntry {
    /// Its id.
    pub id: String,
    /// The space it is in.
    pub space: String,
    /// The space's name, if the device holds it.
    pub space_name: Option<String>,
    /// Its name.
    pub name: String,
    /// Its key, such as `BUG`, which its issues' keys start with.
    pub key: String,
    /// What it is for, in Markdown.
    pub description: Option<String>,
    /// Its components, in order.
    pub components: Vec<String>,
    /// Its milestones: open ones first, by due date, then closed ones.
    pub milestones: Vec<IssueMilestone>,
    /// How many of its issues are in each status.
    pub counts: IssueCounts,
    /// Its issues assigned to the user that are not yet fixed or closed.
    #[ts(type = "number")]
    pub assigned_to_me: u64,
    /// Its issues assigned to nobody that are not yet fixed or closed.
    #[ts(type = "number")]
    pub unassigned: u64,
    /// Each of its components, in order, with how many of its issues are not yet done.
    pub component_counts: Vec<IssueComponentCount>,
    /// The version the server last sent; 0 if only made here so far.
    #[ts(type = "number")]
    pub version: u64,
    /// Whether the user's change to it is not yet final.
    pub pending: bool,
}

/// A space an issue list can be made in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueSpace {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// Issues' navigation: the lists the user can see, and the spaces they are in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssuesNavigation {
    /// The lists, by space name and then by name.
    pub lists: Vec<IssueListEntry>,
    /// The spaces the user can see, by name: where a new list may go, if they may contribute
    /// there.
    pub spaces: Vec<IssueSpace>,
}

/// Which of a list's issues to show. Every condition given must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueFilter {
    /// Only these statuses; none for every status.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub statuses: Vec<String>,
    /// Only issues assigned to this person: an id, `me`, or `none` for those unassigned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub assignee: Option<String>,
    /// Only this severity, or `none` for those without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub severity: Option<String>,
    /// Only this component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub component: Option<String>,
    /// Only this milestone, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub milestone: Option<String>,
    /// Only issues whose title or key holds this text, ignoring case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    /// Fixed issues only if they changed at or after this time (RFC 3339): a board's
    /// recent work, beside what is still to do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fixed_since: Option<String>,
}

/// An issue as a list shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueSummary {
    /// Its id.
    pub id: String,
    /// The list it is in.
    pub list: String,
    /// Its key, such as `BUG-142`; for one not yet numbered, the list's key alone.
    pub key: String,
    /// Its number in its list, once the server has given it one.
    #[ts(type = "number | null")]
    pub number: Option<u64>,
    /// Its title.
    pub title: String,
    /// `triage`, `open`, `progress`, `fixed` or `wontfix`.
    pub status: String,
    /// `low`, `medium`, `high` or `critical`, once triaged.
    pub severity: Option<String>,
    /// Who it is assigned to.
    pub assignee: Option<String>,
    /// Who filed it.
    pub reporter: String,
    /// Its list's component it is in.
    pub component: Option<String>,
    /// Its milestone's id.
    pub milestone: Option<String>,
    /// When it was filed, RFC 3339.
    pub created_at: String,
    /// When it last changed, RFC 3339.
    pub modified_at: String,
    /// How many comments it has.
    #[ts(type = "number")]
    pub comments: u64,
    /// How many files it attaches.
    #[ts(type = "number")]
    pub attachments: u64,
    /// The version the server last sent; 0 if only filed here so far.
    #[ts(type = "number")]
    pub version: u64,
    /// Whether the user's change to it is not yet final.
    pub pending: bool,
    /// Why the server refused filing it, when it did: the user may file it again or discard it.
    pub refused: Option<Refusal>,
}

/// A list's issues, as a filter chooses them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueListView {
    /// The list, if the device holds it.
    pub list: Option<IssueListEntry>,
    /// Its issues the filter chooses, newest first.
    pub issues: Vec<IssueSummary>,
}

/// A comment on an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueCommentView {
    /// Its id.
    pub id: String,
    /// Who wrote it.
    pub author: String,
    /// When, RFC 3339.
    pub created_at: String,
    /// Whether it was changed since.
    pub edited: bool,
    /// What it says, as a rich-text document.
    #[ts(type = "unknown")]
    pub body: Option<Value>,
    /// The files it attaches.
    pub attachments: Vec<AttachmentView>,
    /// The version the server last sent; 0 if only written here so far.
    #[ts(type = "number")]
    pub version: u64,
    /// Whether the user's change to it is not yet final.
    pub pending: bool,
}

/// One issue, with what it says and its comments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueView {
    /// The issue as a list shows it.
    pub issue: IssueSummary,
    /// What it says, as a rich-text document.
    #[ts(type = "unknown")]
    pub description: Option<Value>,
    /// The files it attaches.
    pub attachments: Vec<AttachmentView>,
    /// Its comments, oldest first.
    pub comments: Vec<IssueCommentView>,
    /// Its list.
    pub list: Option<IssueListEntry>,
    /// The support tickets that report it (decision 0106).
    pub reports: Vec<IssueReport>,
    /// How many customers wait on it: its reports whose tickets are not solved.
    #[ts(type = "number")]
    pub waiting: u64,
}

/// One change in an issue's history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct IssueChangeView {
    /// The version it made.
    #[ts(type = "number")]
    pub version: u64,
    /// When, RFC 3339.
    pub at: String,
    /// Who.
    pub by: String,
    /// `create`, `update`, `transition` and so on.
    pub change: String,
    /// What it changed.
    #[ts(type = "unknown")]
    pub changes: Value,
}

// -- Reading --------------------------------------------------------------------------------

fn text(body: &Value, field: &str) -> Option<String> {
    body.get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Whether `status` is done with: fixed or closed.
fn done(status: &str) -> bool {
    matches!(status, "fixed" | "wontfix")
}

/// What the views are made from: the lists, milestones, issues and comments the device holds,
/// with the user's changes not yet final applied.
struct Tracker {
    spaces: BTreeMap<String, String>,
    lists: Vec<IssueListEntry>,
    issues: Vec<Issue>,
    comments: BTreeMap<String, Vec<IssueCommentView>>,
}

/// The last tracker made, for whom, and the count of changes to what it is made from then
/// (migration 19): while the count is the same it is still right.
#[derive(Default)]
pub(crate) struct TrackerCache(RefCell<Option<(i64, PrincipalId, Arc<Tracker>)>>);

/// An issue with what only its own view shows.
#[derive(Clone)]
struct Issue {
    summary: IssueSummary,
    description: Option<Value>,
    attachments: Vec<AttachmentView>,
}

fn list_entry(object: &Object, space_name: Option<String>) -> IssueListEntry {
    let body = &object.body;
    IssueListEntry {
        id: object.id.to_string(),
        space: object.parent.map(|p| p.to_string()).unwrap_or_default(),
        space_name,
        name: text(body, "name").unwrap_or_default(),
        key: text(body, "key").unwrap_or_default(),
        description: text(body, "description"),
        components: components(body),
        milestones: Vec::new(),
        counts: IssueCounts::default(),
        assigned_to_me: 0,
        unassigned: 0,
        component_counts: Vec::new(),
        version: object.version,
        pending: false,
    }
}

fn components(body: &Value) -> Vec<String> {
    body.get("components")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn milestone(object: &Object) -> IssueMilestone {
    IssueMilestone {
        id: object.id.to_string(),
        name: text(&object.body, "name").unwrap_or_default(),
        due: text(&object.body, "due"),
        closed: object.lifecycle_state.as_deref() == Some("closed"),
        open: 0,
        done: 0,
        version: object.version,
        pending: false,
    }
}

fn issue(object: &Object) -> Issue {
    let body = &object.body;
    Issue {
        summary: IssueSummary {
            id: object.id.to_string(),
            list: object.parent.map(|p| p.to_string()).unwrap_or_default(),
            key: String::new(),
            number: body.get("number").and_then(Value::as_u64),
            title: text(body, "title").unwrap_or_default(),
            status: object
                .lifecycle_state
                .clone()
                .unwrap_or_else(|| "triage".to_owned()),
            severity: text(body, "severity"),
            assignee: text(body, "assignee"),
            reporter: object.created_by.to_string(),
            component: text(body, "component"),
            milestone: text(body, "milestone"),
            created_at: rfc3339(object.created_at),
            modified_at: rfc3339(object.modified_at),
            comments: 0,
            attachments: 0,
            version: object.version,
            pending: false,
            refused: None,
        },
        description: body.get("description").filter(|d| !d.is_null()).cloned(),
        attachments: unresolved(body),
    }
}

fn comment(object: &Object) -> IssueCommentView {
    IssueCommentView {
        id: object.id.to_string(),
        author: object.created_by.to_string(),
        created_at: rfc3339(object.created_at),
        edited: object.version > 1,
        body: object.body.get("body").filter(|b| !b.is_null()).cloned(),
        attachments: unresolved(&object.body),
        version: object.version,
        pending: false,
    }
}

/// Sets `field` of an issue from an input that names it: a null clears it.
fn set(slot: &mut Option<String>, input: &Value, field: &str) {
    if let Some(value) = input.get(field) {
        *slot = value.as_str().map(str::to_owned).filter(|s| !s.is_empty());
    }
}

/// Applies an issue's fields as `issue.file` or `issue.update` gives them, and opens one in
/// triage that now has a severity and an assignee, as the app does.
fn apply_fields(issue: &mut Issue, input: &Value) {
    let s = &mut issue.summary;
    if let Some(title) = input.get("title").and_then(Value::as_str) {
        title.trim().clone_into(&mut s.title);
    }
    set(&mut s.severity, input, "severity");
    set(&mut s.assignee, input, "assignee");
    set(&mut s.component, input, "component");
    set(&mut s.milestone, input, "milestone");
    if let Some(description) = input.get("description") {
        issue.description = Some(description.clone()).filter(|d| !d.is_null());
    }
    if input.get("attachments").is_some() {
        issue.attachments = unresolved(input);
    }
    if s.status == "triage" && s.severity.is_some() && s.assignee.is_some() {
        "open".clone_into(&mut s.status);
    }
}

impl LocalStore {
    /// What Issues' views are made from, for `user`: made again only when spaces, Issues'
    /// objects or the outbox have changed since it was last made. One made inside a
    /// transaction is not kept, as what it read may yet be undone.
    fn tracker(&self, user: PrincipalId) -> Result<Arc<Tracker>> {
        let changes: i64 = self
            .conn
            .query_row("SELECT n FROM changed WHERE area = 'issues'", [], |r| {
                r.get(0)
            })
            .map_err(crate::store::storage)?;
        if let Some((at, whose, tracker)) = self.tracker.0.borrow().as_ref()
            && *at == changes
            && *whose == user
        {
            return Ok(Arc::clone(tracker));
        }
        let tracker = Arc::new(Tracker::make(self, user)?);
        if self.conn.is_autocommit() {
            *self.tracker.0.borrow_mut() = Some((changes, user, Arc::clone(&tracker)));
        }
        Ok(tracker)
    }
}

impl Tracker {
    fn make(store: &LocalStore, user: PrincipalId) -> Result<Self> {
        let entries = store.outbox()?;
        let pending = pending_of(&entries, APP, "issue.file");
        // The directory names the spaces, which the device need not hold (decision 0184).
        let mut spaces: BTreeMap<String, String> = store
            .directory()?
            .map(|d| d.navigation)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.type_name == builtin::space().as_str())
            .map(|e| (e.id, e.name))
            .collect();
        spaces.extend(
            store
                .objects_of_type(builtin::space().as_str())?
                .into_iter()
                .map(|s| (s.id.to_string(), text(&s.body, "name").unwrap_or_default())),
        );
        let mut lists: Vec<IssueListEntry> = store
            .objects_of_type(builtin::issue_list().as_str())?
            .iter()
            .map(|l| {
                let space = l.parent.map(|p| p.to_string()).unwrap_or_default();
                list_entry(l, spaces.get(&space).cloned())
            })
            .collect();
        for m in store.objects_of_type(builtin::issue_milestone().as_str())? {
            let parent = m.parent.map(|p| p.to_string()).unwrap_or_default();
            if let Some(list) = lists.iter_mut().find(|l| l.id == parent) {
                list.milestones.push(milestone(&m));
            }
        }
        let issues: Vec<Issue> = store
            .objects_of_type(builtin::issue().as_str())?
            .iter()
            .map(issue)
            .collect();
        let mut comments: BTreeMap<String, Vec<IssueCommentView>> = BTreeMap::new();
        let mut held = store.objects_of_type(builtin::issue_comment().as_str())?;
        held.sort_by_key(|c| c.id);
        for c in held {
            if let Some(parent) = c.parent {
                comments
                    .entry(parent.to_string())
                    .or_default()
                    .push(comment(&c));
            }
        }
        let mut tracker = Self {
            spaces,
            lists,
            issues,
            comments,
        };
        tracker.apply(&pending, user);
        tracker.settle(user);
        Ok(tracker)
    }

    /// Shows the user's changes that are not final, as Issues will apply them.
    fn apply(&mut self, pending: &[Pending<'_>], user: PrincipalId) {
        for p in pending {
            let input = p.input;
            match p.name {
                "issue.file" => self.apply_file(p, user),
                "issue.update" => {
                    if let Some(issue) = self.issue_mut(p.id("issue")) {
                        apply_fields(issue, input);
                        issue.summary.pending = true;
                    }
                }
                "issue.status" => {
                    let status = text(input, "status");
                    if let Some(issue) = self.issue_mut(p.id("issue"))
                        && let Some(status) = status.filter(|s| STATUSES.contains(&s.as_str()))
                    {
                        issue.summary.status = status;
                        issue.summary.pending = true;
                    }
                }
                name if name.starts_with("comment.") => self.apply_comment(p, user),
                _ => self.apply_list(p),
            }
        }
    }

    /// A change to a list or a milestone that is not final.
    fn apply_list(&mut self, p: &Pending<'_>) {
        let input = p.input;
        match p.name {
            "list.create" if !p.refused => {
                let Some(id) = p.id("id") else { return };
                if self.lists.iter().any(|l| l.id == id.to_string()) {
                    return;
                }
                let space = text(input, "space").unwrap_or_default();
                self.lists.push(IssueListEntry {
                    id: id.to_string(),
                    space_name: self.spaces.get(&space).cloned(),
                    space,
                    name: text(input, "name").unwrap_or_default(),
                    key: text(input, "key").unwrap_or_default().to_uppercase(),
                    description: text(input, "description"),
                    components: components(input),
                    milestones: Vec::new(),
                    counts: IssueCounts::default(),
                    assigned_to_me: 0,
                    unassigned: 0,
                    component_counts: Vec::new(),
                    version: 0,
                    pending: true,
                });
            }
            "list.update" => {
                let Some(list) = self.list_mut(p.id("list")) else {
                    return;
                };
                if let Some(name) = text(input, "name") {
                    list.name = name;
                }
                if let Some(key) = text(input, "key") {
                    list.key = key.to_uppercase();
                }
                if input.get("description").is_some() {
                    list.description = text(input, "description");
                }
                if input.get("components").is_some() {
                    list.components = components(input);
                }
                list.pending = true;
            }
            "milestone.create" if !p.refused => {
                let Some(id) = p.id("id") else { return };
                let Some(list) = self.list_mut(p.id("list")) else {
                    return;
                };
                if list.milestones.iter().all(|m| m.id != id.to_string()) {
                    list.milestones.push(IssueMilestone {
                        id: id.to_string(),
                        name: text(input, "name").unwrap_or_default(),
                        due: text(input, "due"),
                        closed: false,
                        open: 0,
                        done: 0,
                        version: 0,
                        pending: true,
                    });
                }
            }
            "milestone.update" => {
                let Some(id) = p.id("milestone").map(|m| m.to_string()) else {
                    return;
                };
                let Some(m) = self
                    .lists
                    .iter_mut()
                    .flat_map(|l| l.milestones.iter_mut())
                    .find(|m| m.id == id)
                else {
                    return;
                };
                if let Some(name) = text(input, "name") {
                    m.name = name;
                }
                if input.get("due").is_some() {
                    m.due = text(input, "due");
                }
                if let Some(closed) = input.get("closed").and_then(Value::as_bool) {
                    m.closed = closed;
                }
                m.pending = true;
            }
            _ => {}
        }
    }

    /// A comment posted, changed or removed, not yet final.
    fn apply_comment(&mut self, p: &Pending<'_>, user: PrincipalId) {
        let input = p.input;
        match p.name {
            "comment.post" if !p.refused => {
                let (Some(id), Some(on)) = (p.id("id"), p.id("issue")) else {
                    return;
                };
                let shown = self.comments.entry(on.to_string()).or_default();
                if shown.iter().all(|c| c.id != id.to_string()) {
                    shown.push(IssueCommentView {
                        id: id.to_string(),
                        author: user.to_string(),
                        created_at: rfc3339(p.change.created_at),
                        edited: false,
                        body: input.get("body").filter(|b| !b.is_null()).cloned(),
                        attachments: unresolved(input),
                        version: 0,
                        pending: true,
                    });
                }
            }
            "comment.edit" | "comment.delete" => {
                let Some(id) = p.id("comment").map(|c| c.to_string()) else {
                    return;
                };
                for shown in self.comments.values_mut() {
                    if p.name == "comment.delete" {
                        shown.retain(|c| c.id != id);
                    } else if let Some(c) = shown.iter_mut().find(|c| c.id == id) {
                        c.body = input.get("body").filter(|b| !b.is_null()).cloned();
                        if input.get("attachments").is_some() {
                            c.attachments = unresolved(input);
                        }
                        c.edited = true;
                        c.pending = true;
                    }
                }
            }
            _ => {}
        }
    }

    /// An issue filed here: shown, unnumbered, until the server has it; or, refused, with why.
    fn apply_file(&mut self, p: &Pending<'_>, user: PrincipalId) {
        let Some(id) = p.id("id") else { return };
        if self.issues.iter().any(|i| i.summary.id == id.to_string()) {
            // The server has it: what it holds is what shows.
            return;
        }
        let at = rfc3339(p.change.created_at);
        let mut filed = Issue {
            summary: IssueSummary {
                id: id.to_string(),
                list: text(p.input, "list").unwrap_or_default(),
                key: String::new(),
                number: None,
                title: String::new(),
                status: "triage".to_owned(),
                severity: None,
                assignee: None,
                reporter: user.to_string(),
                component: None,
                milestone: None,
                created_at: at.clone(),
                modified_at: at,
                comments: 0,
                attachments: 0,
                version: 0,
                pending: true,
                refused: p.change.outcome.as_ref().map(refusal).filter(|_| p.refused),
            },
            description: None,
            attachments: Vec::new(),
        };
        apply_fields(&mut filed, p.input);
        self.issues.push(filed);
    }

    /// Fills in what is worked out from the rest: keys, comment counts, and each list's and
    /// milestone's counts.
    fn settle(&mut self, user: PrincipalId) {
        let me = user.to_string();
        let keys: BTreeMap<String, String> = self
            .lists
            .iter()
            .map(|l| (l.id.clone(), l.key.clone()))
            .collect();
        for i in &mut self.issues {
            let s = &mut i.summary;
            let key = keys.get(&s.list).cloned().unwrap_or_default();
            s.key = match s.number {
                Some(n) => format!("{key}-{n}"),
                None => key,
            };
            s.comments = count(self.comments.get(&s.id).map_or(0, Vec::len));
            s.attachments = count(i.attachments.len());
        }
        for list in &mut self.lists {
            for i in self.issues.iter().filter(|i| i.summary.list == list.id) {
                let s = &i.summary;
                list.counts.add(&s.status);
                if !done(&s.status) {
                    match s.assignee.as_deref() {
                        Some(a) if a == me => list.assigned_to_me += 1,
                        None => list.unassigned += 1,
                        Some(_) => {}
                    }
                }
                if let Some(m) = list
                    .milestones
                    .iter_mut()
                    .find(|m| Some(&m.id) == s.milestone.as_ref())
                {
                    if done(&s.status) {
                        m.done += 1;
                    } else {
                        m.open += 1;
                    }
                }
            }
            list.component_counts = list
                .components
                .iter()
                .map(|name| IssueComponentCount {
                    name: name.clone(),
                    open: count(
                        self.issues
                            .iter()
                            .filter(|i| {
                                i.summary.list == list.id
                                    && !done(&i.summary.status)
                                    && i.summary.component.as_ref() == Some(name)
                            })
                            .count(),
                    ),
                })
                .collect();
            list.milestones.sort_by(|a, b| {
                (a.closed, a.due.is_none(), &a.due, &a.name).cmp(&(
                    b.closed,
                    b.due.is_none(),
                    &b.due,
                    &b.name,
                ))
            });
        }
        self.lists.sort_by_cached_key(|l| {
            (
                l.space_name.clone().unwrap_or_default().to_lowercase(),
                l.name.to_lowercase(),
            )
        });
        // Newest first: those not yet numbered, then by number down.
        self.issues.sort_by(|a, b| {
            (b.summary.number.is_none(), b.summary.number, &b.summary.id).cmp(&(
                a.summary.number.is_none(),
                a.summary.number,
                &a.summary.id,
            ))
        });
    }

    fn list_mut(&mut self, id: Option<ObjectId>) -> Option<&mut IssueListEntry> {
        let id = id?.to_string();
        self.lists.iter_mut().find(|l| l.id == id)
    }

    fn issue_mut(&mut self, id: Option<ObjectId>) -> Option<&mut Issue> {
        let id = id?.to_string();
        self.issues.iter_mut().find(|i| i.summary.id == id)
    }

    fn list(&self, id: &str) -> Option<IssueListEntry> {
        self.lists.iter().find(|l| l.id == id).cloned()
    }
}

/// A time as RFC 3339 writes it, if it is one.
fn moment(text: &str) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339).ok()
}

impl IssueFilter {
    fn keeps(&self, s: &IssueSummary, user: PrincipalId) -> bool {
        if !self.statuses.is_empty() && !self.statuses.contains(&s.status) {
            return false;
        }
        if s.status == "fixed"
            && let Some(since) = self.fixed_since.as_deref().and_then(moment)
            && moment(&s.modified_at).is_none_or(|changed| changed < since)
        {
            return false;
        }
        let matches =
            |wanted: Option<&String>, value: Option<&String>| match wanted.map(String::as_str) {
                None => true,
                Some("none") => value.is_none(),
                Some(w) => value.map(String::as_str) == Some(w),
            };
        let me = user.to_string();
        let assignee = match self.assignee.as_deref() {
            Some("me") => Some(&me),
            _ => self.assignee.as_ref(),
        };
        if !matches(assignee, s.assignee.as_ref())
            || !matches(self.severity.as_ref(), s.severity.as_ref())
            || !matches(self.component.as_ref(), s.component.as_ref())
            || !matches(self.milestone.as_ref(), s.milestone.as_ref())
        {
            return false;
        }
        match self
            .text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            None => true,
            Some(t) => {
                let t = t.to_lowercase();
                s.title.to_lowercase().contains(&t) || s.key.to_lowercase().contains(&t)
            }
        }
    }
}

impl LocalStore {
    /// Issues' navigation, for `user`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn issues_navigation(&self, user: PrincipalId) -> Result<IssuesNavigation> {
        let tracker = self.tracker(user)?;
        // An archived space (spec 10.1) takes no new list, and its lists leave the sidebar:
        // their issues are still found by search, and read.
        let archived: std::collections::BTreeSet<String> = self
            .archived_spaces()?
            .iter()
            .map(ToString::to_string)
            .collect();
        let mut spaces: Vec<IssueSpace> = tracker
            .spaces
            .iter()
            .filter(|(id, _)| !archived.contains(*id))
            .map(|(id, name)| IssueSpace {
                id: id.clone(),
                name: name.clone(),
            })
            .collect();
        spaces.sort_by_cached_key(|s| (s.name.to_lowercase(), s.id.clone()));
        Ok(IssuesNavigation {
            lists: tracker
                .lists
                .iter()
                .filter(|l| !archived.contains(&l.space))
                .cloned()
                .collect(),
            spaces,
        })
    }

    /// A list's issues that `filter` chooses, for `user`, newest first. Issues of every list
    /// when `list` is none.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn issue_list(
        &self,
        user: PrincipalId,
        list: Option<ObjectId>,
        filter: &IssueFilter,
    ) -> Result<IssueListView> {
        let tracker = self.tracker(user)?;
        let list = list.map(|l| l.to_string());
        let issues = tracker
            .issues
            .iter()
            .filter(|i| list.as_ref().is_none_or(|l| &i.summary.list == l))
            .filter(|i| filter.keeps(&i.summary, user))
            .map(|i| i.summary.clone())
            .collect();
        Ok(IssueListView {
            list: list.and_then(|l| tracker.list(&l)),
            issues,
        })
    }

    /// The issues assigned to `user` and not done, for Home (decision 0113): the most severe
    /// first, those without a severity last, then the most lately changed; each with its
    /// list's name.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn home_issues(&self, user: PrincipalId) -> Result<Vec<crate::home::HomeIssue>> {
        let tracker = self.tracker(user)?;
        let filter = IssueFilter {
            statuses: ["triage", "open", "progress"].map(str::to_owned).to_vec(),
            assignee: Some("me".to_owned()),
            ..IssueFilter::default()
        };
        let rank = |s: &IssueSummary| {
            ["critical", "high", "medium", "low"]
                .iter()
                .position(|v| Some(*v) == s.severity.as_deref())
                .unwrap_or(4)
        };
        let mut issues: Vec<crate::home::HomeIssue> = tracker
            .issues
            .iter()
            .filter(|i| filter.keeps(&i.summary, user))
            .map(|i| crate::home::HomeIssue {
                list_name: tracker
                    .list(&i.summary.list)
                    .map(|l| l.name)
                    .unwrap_or_default(),
                issue: i.summary.clone(),
            })
            .collect();
        issues.sort_by(|a, b| {
            rank(&a.issue)
                .cmp(&rank(&b.issue))
                .then_with(|| b.issue.modified_at.cmp(&a.issue.modified_at))
                .then_with(|| a.issue.id.cmp(&b.issue.id))
        });
        Ok(issues)
    }

    /// One issue with its comments, for `user`; none if the device does not hold it.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn issue_view(&self, user: PrincipalId, id: ObjectId) -> Result<Option<IssueView>> {
        let tracker = self.tracker(user)?;
        let id = id.to_string();
        let Some(held) = tracker.issues.iter().find(|i| i.summary.id == id).cloned() else {
            return Ok(None);
        };
        let mut comments = tracker.comments.get(&id).cloned().unwrap_or_default();
        let mut attachments = held.attachments;
        self.resolve_attachments(&mut attachments)?;
        for c in &mut comments {
            self.resolve_attachments(&mut c.attachments)?;
        }
        let (reports, waiting) = match held.summary.id.parse() {
            Ok(issue) => self.issue_reports(issue)?,
            Err(_) => (Vec::new(), 0),
        };
        Ok(Some(IssueView {
            reports,
            waiting,
            list: tracker.list(&held.summary.list),
            issue: held.summary,
            description: held.description,
            attachments,
            comments,
        }))
    }
}

// -- Acting ---------------------------------------------------------------------------------

/// An action of Issues', ordered after the user's other changes to `object`.
fn act(object: ObjectId, name: &str, input: Value) -> Op {
    Op::Act {
        object,
        app: APP.to_owned(),
        name: name.to_owned(),
        target: None,
        input,
    }
}

/// The fields of `changes` that `allowed` names, with ids checked; others are not passed on.
fn fields_of(changes: &Value, allowed: &[&str]) -> Result<Map<String, Value>> {
    let given = changes
        .as_object()
        .ok_or_else(|| ClientError::NotAllowed("changes are an object of fields".into()))?;
    let mut kept = Map::new();
    for (field, value) in given {
        if !allowed.contains(&field.as_str()) {
            return Err(ClientError::NotAllowed(format!(
                "`{field}` is not a field this changes"
            )));
        }
        if matches!(field.as_str(), "milestone" | "assignee")
            && let Some(id) = value.as_str()
        {
            parse_id(id)?;
        }
        if field == "status" || field == "severity" {
            let known: &[&str] = if field == "status" {
                &STATUSES
            } else {
                &SEVERITIES
            };
            if let Some(v) = value.as_str()
                && !known.contains(&v)
            {
                return Err(ClientError::NotAllowed(format!(
                    "{v:?} is not a {field}: it is one of {}",
                    known.join(", ")
                )));
            }
        }
        kept.insert(field.clone(), value.clone());
    }
    Ok(kept)
}

/// The earlier `name` on `field` = `id` still waiting, not yet sent, that nothing waits on:
/// what a new change to the same object folds into.
fn waiting<'a>(entries: &'a [Entry], name: &str, field: &str, id: &str) -> Option<&'a Value> {
    entries
        .iter()
        .filter(|e| e.outcome.is_none())
        .filter(|e| entries.iter().all(|w| w.after != Some(e.mutation.id)))
        .filter_map(|e| match &e.mutation.op {
            Op::Act {
                app,
                name: n,
                input,
                ..
            } if app == APP
                && n == name
                && input.get(field).and_then(Value::as_str) == Some(id) =>
            {
                Some(input)
            }
            _ => None,
        })
        .next_back()
}

/// Whether `op` is Issues' `name` on `field` = `id`.
fn same(op: &Op, name: &str, field: &str, id: &str) -> bool {
    matches!(op, Op::Act { app, name: n, input, .. }
        if app == APP && n == name && input.get(field).and_then(Value::as_str) == Some(id))
}

impl Account {
    /// Sends a change to an object's fields, folded into the user's earlier one that still
    /// waits, so that the second does not conflict with the first.
    async fn change(
        &self,
        name: &'static str,
        field: &'static str,
        object: ObjectId,
        changes: Map<String, Value>,
    ) -> Result<()> {
        let base = self.base(object).await?;
        let key = object.to_string();
        self.handle
            .call(move |shared| {
                shared.with_store(|s| {
                    let entries = s.outbox()?;
                    let mut input = waiting(&entries, name, field, &key)
                        .cloned()
                        .unwrap_or_else(|| json!({ field: key, "base": base }));
                    if let Some(fields) = input.as_object_mut() {
                        fields.extend(changes);
                    }
                    s.enqueue_replacing(act(object, name, input), |op| same(op, name, field, &key))
                        .map(drop)
                })?;
                shared.wake_outbox();
                shared.changed(crate::view::Change::Outbox {
                    account: shared.view()?.id,
                });
                shared.changed(crate::view::Change::Objects {
                    account: shared.view()?.id,
                });
                Ok(())
            })
            .await
    }

    /// Makes an issue list in a space, with a key its issues' keys start with (`BUG`). Returns
    /// its id.
    ///
    /// # Errors
    /// If an id is not valid, or the outbox cannot be written.
    pub async fn create_issue_list(
        &self,
        space: &str,
        name: &str,
        key: &str,
        description: Option<String>,
        components: Vec<String>,
    ) -> Result<String> {
        let space = parse_id(space)?;
        let id = ObjectId::generate();
        let mut input = json!({
            "id": id.to_string(),
            "space": space.to_string(),
            "name": name,
            "key": key,
            "components": components,
        });
        if let Some(description) = description {
            input["description"] = json!(description);
        }
        self.enqueue(act(id, "list.create", input)).await?;
        Ok(id.to_string())
    }

    /// Changes a list: any of `name`, `key`, `description` and `components`.
    ///
    /// # Errors
    /// If `list` is not an id, a field is not one of these, or the outbox cannot be written.
    pub async fn update_issue_list(&self, list: &str, changes: &Value) -> Result<()> {
        let list = parse_id(list)?;
        let fields = fields_of(changes, &["name", "key", "description", "components"])?;
        self.change("list.update", "list", list, fields).await
    }

    /// Makes a milestone in a list, due on `due` (`2026-12-04`) if given. Returns its id.
    ///
    /// # Errors
    /// If `list` is not an id, or the outbox cannot be written.
    pub async fn create_milestone(
        &self,
        list: &str,
        name: &str,
        due: Option<String>,
    ) -> Result<String> {
        let list = parse_id(list)?;
        let id = ObjectId::generate();
        let mut input = json!({ "id": id.to_string(), "list": list.to_string(), "name": name });
        if let Some(due) = due {
            input["due"] = json!(due);
        }
        self.enqueue(act(id, "milestone.create", input)).await?;
        Ok(id.to_string())
    }

    /// Changes a milestone: any of `name`, `due` and `closed`.
    ///
    /// # Errors
    /// If `milestone` is not an id, a field is not one of these, or the outbox cannot be
    /// written.
    pub async fn update_milestone(&self, milestone: &str, changes: &Value) -> Result<()> {
        let milestone = parse_id(milestone)?;
        let fields = fields_of(changes, &["name", "due", "closed"])?;
        self.change("milestone.update", "milestone", milestone, fields)
            .await
    }

    /// Files an issue in a list, with its `title` and any of its other fields. Returns its id.
    ///
    /// # Errors
    /// If `list` is not an id, there is no title, a field is not an issue's, or the outbox
    /// cannot be written.
    pub async fn file_issue(&self, list: &str, fields: &Value) -> Result<String> {
        let list = parse_id(list)?;
        let mut input = fields_of(fields, &ISSUE_FIELDS)?;
        if input
            .get("title")
            .and_then(Value::as_str)
            .is_none_or(|t| t.trim().is_empty())
        {
            return Err(ClientError::NotAllowed("an issue needs a title".into()));
        }
        let id = ObjectId::generate();
        input.insert("id".into(), json!(id.to_string()));
        input.insert("list".into(), json!(list.to_string()));
        self.enqueue(act(id, "issue.file", Value::Object(input)))
            .await?;
        Ok(id.to_string())
    }

    /// Changes an issue's fields: any of its title, description, severity, component,
    /// milestone, assignee and attachments; a null clears one.
    ///
    /// # Errors
    /// If `issue` is not an id, a field is not an issue's, or the outbox cannot be written.
    pub async fn update_issue(&self, issue: &str, changes: &Value) -> Result<()> {
        let issue = parse_id(issue)?;
        let fields = fields_of(changes, &ISSUE_FIELDS)?;
        if fields.is_empty() {
            return Ok(());
        }
        self.change("issue.update", "issue", issue, fields).await
    }

    /// Moves an issue to `status`: `triage`, `open`, `progress`, `fixed` or `wontfix`. A move
    /// made while an earlier one still waits replaces it.
    ///
    /// # Errors
    /// If `issue` is not an id, the status is not one of these, or the outbox cannot be
    /// written.
    pub async fn set_issue_status(&self, issue: &str, status: &str) -> Result<()> {
        let issue = parse_id(issue)?;
        fields_of(&json!({ "status": status }), &["status"])?;
        let key = issue.to_string();
        self.enqueue_replacing(
            act(
                issue,
                "issue.status",
                json!({ "issue": key, "status": status }),
            ),
            move |op| same(op, "issue.status", "issue", &key),
        )
        .await
        .map(drop)
    }

    /// Comments on an issue. Returns the comment's id.
    ///
    /// # Errors
    /// If an id is not valid, or the outbox cannot be written.
    pub async fn post_issue_comment(
        &self,
        issue: &str,
        body: Value,
        attachments: &[String],
    ) -> Result<String> {
        let issue = parse_id(issue)?;
        let files = attachments
            .iter()
            .map(|a| parse_id(a).map(|a| a.to_string()))
            .collect::<Result<Vec<_>>>()?;
        let id = ObjectId::generate();
        let mut input = json!({ "id": id.to_string(), "issue": issue.to_string(), "body": body });
        if !files.is_empty() {
            input["attachments"] = json!(files);
        }
        // About the issue, so that it follows the issue's filing when that still waits.
        self.enqueue(act(issue, "comment.post", input)).await?;
        Ok(id.to_string())
    }

    /// Changes the user's own comment, and the files it attaches if `attachments` says.
    ///
    /// # Errors
    /// If an id is not valid, or the outbox cannot be written.
    pub async fn edit_issue_comment(
        &self,
        comment: &str,
        body: Value,
        attachments: Option<Vec<String>>,
    ) -> Result<()> {
        let comment = parse_id(comment)?;
        let mut fields = Map::new();
        fields.insert("body".into(), body);
        if let Some(files) = attachments {
            for f in &files {
                parse_id(f)?;
            }
            fields.insert("attachments".into(), json!(files));
        }
        self.change("comment.edit", "comment", comment, fields)
            .await
    }

    /// Moves a comment to the trash: the user's own, or any if they may manage it.
    ///
    /// # Errors
    /// If `comment` is not an id, or the outbox cannot be written.
    pub async fn delete_issue_comment(&self, comment: &str) -> Result<()> {
        let comment = parse_id(comment)?;
        let base = self.base(comment).await?;
        self.enqueue(act(
            comment,
            "comment.delete",
            json!({ "comment": comment.to_string(), "base": base }),
        ))
        .await
        .map(drop)
    }

    /// An issue's history, oldest first, from the server. Needs the device to be online.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user cannot view
    /// it.
    pub async fn issue_history(&self, issue: &str) -> Result<Vec<IssueChangeView>> {
        let issue = parse_id(issue)?;
        self.handle
            .call_async(move |shared| async move {
                let objects = shared.online()?;
                let mut request = objects.history_request();
                request.get().set_id(issue.as_uuid().as_bytes());
                let response = request.send().promise.await?;
                let protocol = |e: capnp::Error| ClientError::Protocol(e.to_string());
                let mut shown = Vec::new();
                for v in response.get()?.get_versions()? {
                    let text = |t: capnp::Result<capnp::text::Reader<'_>>| -> Result<String> {
                        t.map_err(protocol)?
                            .to_string()
                            .map_err(|e| ClientError::Protocol(e.to_string()))
                    };
                    let by = uuid::Uuid::from_slice(v.get_by().map_err(protocol)?)
                        .map(|u| PrincipalId::from_uuid(u).to_string())
                        .unwrap_or_default();
                    let changes = text(v.get_changes())?;
                    shown.push(IssueChangeView {
                        version: v.get_version(),
                        at: rfc3339(
                            scribant_proto::convert::from_micros(v.get_at())
                                .map_err(|e| ClientError::Protocol(e.to_string()))?,
                        ),
                        by,
                        change: text(v.get_change())?,
                        changes: serde_json::from_str(&changes).unwrap_or(Value::Null),
                    });
                }
                Ok(shown)
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::too_many_lines, reason = "tests")]

    use super::*;

    fn summary(status: &str, assignee: Option<&str>, severity: Option<&str>) -> IssueSummary {
        IssueSummary {
            id: ObjectId::generate().to_string(),
            list: String::new(),
            key: "BUG-7".into(),
            number: Some(7),
            title: "Sync stalls after the Mac wakes".into(),
            status: status.into(),
            severity: severity.map(str::to_owned),
            assignee: assignee.map(str::to_owned),
            reporter: String::new(),
            component: Some("Sync engine".into()),
            milestone: None,
            created_at: String::new(),
            modified_at: String::new(),
            comments: 0,
            attachments: 0,
            version: 1,
            pending: false,
            refused: None,
        }
    }

    #[test]
    fn a_filter_keeps_only_what_every_condition_allows() {
        let me = PrincipalId::generate();
        let mine = summary("open", Some(&me.to_string()), Some("high"));
        let nobodys = summary("triage", None, None);
        let all = IssueFilter::default();
        assert!(all.keeps(&mine, me) && all.keeps(&nobodys, me));
        let assigned = IssueFilter {
            assignee: Some("me".into()),
            ..IssueFilter::default()
        };
        assert!(assigned.keeps(&mine, me) && !assigned.keeps(&nobodys, me));
        let unassigned = IssueFilter {
            assignee: Some("none".into()),
            severity: Some("none".into()),
            ..IssueFilter::default()
        };
        assert!(!unassigned.keeps(&mine, me) && unassigned.keeps(&nobodys, me));
        let triage = IssueFilter {
            statuses: vec!["triage".into()],
            text: Some("  bug-7 ".into()),
            ..IssueFilter::default()
        };
        assert!(!triage.keeps(&mine, me) && triage.keeps(&nobodys, me));
        let words = IssueFilter {
            text: Some("WAKES".into()),
            component: Some("Mail gateway".into()),
            ..IssueFilter::default()
        };
        assert!(!words.keeps(&mine, me));
        // A board keeps the issues fixed lately, and what is still to do whenever it changed.
        let mut fixed = summary("fixed", None, None);
        fixed.modified_at = "2026-12-10T09:00:00.5Z".into();
        let lately = IssueFilter {
            statuses: vec!["open".into(), "fixed".into()],
            fixed_since: Some("2026-12-10T09:00:00Z".into()),
            ..IssueFilter::default()
        };
        assert!(lately.keeps(&fixed, me) && lately.keeps(&mine, me));
        let later = IssueFilter {
            fixed_since: Some("2026-12-11T00:00:00Z".into()),
            ..lately
        };
        assert!(!later.keeps(&fixed, me) && later.keeps(&mine, me));
    }

    #[test]
    fn a_change_opens_an_issue_in_triage_once_it_has_a_severity_and_an_assignee() {
        let mut held = Issue {
            summary: summary("triage", None, None),
            description: None,
            attachments: Vec::new(),
        };
        apply_fields(&mut held, &json!({ "severity": "low" }));
        assert_eq!(held.summary.status, "triage");
        apply_fields(
            &mut held,
            &json!({ "assignee": PrincipalId::generate().to_string(), "component": null, "title": " New " }),
        );
        assert_eq!(held.summary.status, "open");
        assert_eq!(held.summary.component, None);
        assert_eq!(held.summary.title, "New");
    }

    fn held(
        store: &mut LocalStore,
        id: ObjectId,
        path: &[ObjectId],
        type_name: scribant_model::TypeName,
        state: Option<&str>,
        body: Value,
    ) -> Object {
        let mut o = crate::store::tests::object(id, path, 1);
        o.type_ref.name = type_name;
        o.lifecycle_state = state.map(str::to_owned);
        o.body = body;
        store.apply_objects(std::slice::from_ref(&o), &[]).unwrap();
        o
    }

    /// Spec 10.1: an archived space takes no new list, and its lists and its folders leave
    /// Issues' and Docs' sidebars until it is brought back.
    #[test]
    fn an_archived_space_leaves_the_sidebars() {
        let mut store = LocalStore::open(
            &crate::store::tests::temp_folder(),
            &crate::secrets::Secret::random().unwrap(),
        )
        .unwrap();
        let me = PrincipalId::generate();
        let (root, kept, shelved) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        for (space, name, key) in [(kept, "Engineering", "BUG"), (shelved, "Old", "OLD")] {
            held(
                &mut store,
                space,
                &[root],
                builtin::space(),
                Some("active"),
                json!({ "name": name }),
            );
            held(
                &mut store,
                ObjectId::generate(),
                &[root, space],
                builtin::issue_list(),
                None,
                json!({ "name": name, "key": key }),
            );
        }
        let shown = |store: &LocalStore| {
            let issues = store.issues_navigation(me).unwrap();
            let docs = store.docs_navigation(me).unwrap();
            (
                issues
                    .lists
                    .iter()
                    .map(|l| l.key.clone())
                    .collect::<Vec<_>>(),
                issues
                    .spaces
                    .iter()
                    .map(|s| s.name.clone())
                    .collect::<Vec<_>>(),
                docs.spaces
                    .iter()
                    .map(|s| s.name.clone())
                    .collect::<Vec<_>>(),
            )
        };
        let both = vec!["Engineering".to_owned(), "Old".to_owned()];
        assert_eq!(
            shown(&store),
            (
                vec!["BUG".to_owned(), "OLD".to_owned()],
                both.clone(),
                both.clone()
            )
        );

        let archive = |store: &mut LocalStore, version: u64, state: &str| {
            let mut space = crate::store::tests::object(shelved, &[root], version);
            space.type_ref.name = builtin::space();
            space.lifecycle_state = Some(state.to_owned());
            space.body = json!({ "name": "Old" });
            store.apply_objects(&[space], &[]).unwrap();
        };
        archive(&mut store, 2, "archived");
        let one = vec!["Engineering".to_owned()];
        assert_eq!(shown(&store), (vec!["BUG".to_owned()], one.clone(), one));
        // Its issues are still held, to be found and read.
        assert_eq!(store.tracker(me).unwrap().lists.len(), 2);

        archive(&mut store, 3, "active");
        assert_eq!(shown(&store).2, both);
    }

    #[test]
    fn the_views_are_made_again_only_when_what_they_are_made_from_changes() {
        let mut store = LocalStore::open(
            &crate::store::tests::temp_folder(),
            &crate::secrets::Secret::random().unwrap(),
        )
        .unwrap();
        let me = PrincipalId::generate();
        let (root, space, list, channel, bug) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        held(
            &mut store,
            space,
            &[root],
            builtin::space(),
            None,
            json!({ "name": "Engineering" }),
        );
        held(
            &mut store,
            list,
            &[root, space],
            builtin::issue_list(),
            None,
            json!({ "name": "Bugs", "key": "BUG" }),
        );
        held(
            &mut store,
            channel,
            &[root, space],
            builtin::chat_channel(),
            None,
            json!({ "name": "general" }),
        );
        let first = store.tracker(me).unwrap();
        assert!(
            Arc::ptr_eq(&first, &store.tracker(me).unwrap()),
            "made again with nothing changed"
        );

        // A message is nothing Issues shows.
        held(
            &mut store,
            ObjectId::generate(),
            &[root, space, channel],
            builtin::chat_message(),
            None,
            json!({ "text": "hello" }),
        );
        assert!(
            Arc::ptr_eq(&first, &store.tracker(me).unwrap()),
            "made again for a message"
        );
        // Another user's views are their own.
        assert!(!Arc::ptr_eq(
            &first,
            &store.tracker(PrincipalId::generate()).unwrap()
        ));

        // An issue held, changed and gone each shows.
        held(
            &mut store,
            bug,
            &[root, space, list],
            builtin::issue(),
            Some("triage"),
            json!({ "number": 1, "title": "Sync stalls" }),
        );
        assert_eq!(
            store
                .issue_list(me, None, &IssueFilter::default())
                .unwrap()
                .issues
                .len(),
            1
        );
        let mut changed = crate::store::tests::object(bug, &[root, space, list], 2);
        changed.type_ref.name = builtin::issue();
        changed.lifecycle_state = Some("open".into());
        changed.body = json!({ "number": 1, "title": "Sync stalls after waking" });
        store
            .apply_objects(std::slice::from_ref(&changed), &[])
            .unwrap();
        let shown = store
            .issue_list(me, None, &IssueFilter::default())
            .unwrap()
            .issues;
        assert_eq!(
            (shown[0].title.as_str(), shown[0].status.as_str()),
            ("Sync stalls after waking", "open")
        );
        // A change of the user's, and its going, each show.
        store
            .enqueue(act(
                bug,
                "issue.status",
                json!({ "issue": bug.to_string(), "status": "progress" }),
            ))
            .unwrap();
        assert_eq!(
            store
                .issue_list(me, None, &IssueFilter::default())
                .unwrap()
                .issues[0]
                .status,
            "progress"
        );
        store.conn.execute("DELETE FROM outbox", []).unwrap();
        assert_eq!(
            store
                .issue_list(me, None, &IssueFilter::default())
                .unwrap()
                .issues[0]
                .status,
            "open"
        );
        // Whatever writes it, as forgetting what the device can no longer see does.
        store
            .conn
            .execute(
                "DELETE FROM objects WHERE id = ?1",
                [bug.as_uuid().as_bytes()],
            )
            .unwrap();
        assert!(
            store
                .issue_list(me, None, &IssueFilter::default())
                .unwrap()
                .issues
                .is_empty()
        );
        // A space renamed shows in Issues' navigation.
        let mut renamed = crate::store::tests::object(space, &[root], 2);
        renamed.type_ref.name = builtin::space();
        renamed.body = json!({ "name": "Platform" });
        store
            .apply_objects(std::slice::from_ref(&renamed), &[])
            .unwrap();
        assert_eq!(
            store.issues_navigation(me).unwrap().lists[0]
                .space_name
                .as_deref(),
            Some("Platform")
        );
    }

    #[test]
    fn the_views_show_what_is_held_with_the_users_changes_not_yet_final() {
        let mut store = LocalStore::open(
            &crate::store::tests::temp_folder(),
            &crate::secrets::Secret::random().unwrap(),
        )
        .unwrap();
        let me = PrincipalId::generate();
        let (root, space, list, release, bug, other) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        held(
            &mut store,
            space,
            &[root],
            builtin::space(),
            None,
            json!({ "name": "Engineering" }),
        );
        held(
            &mut store,
            list,
            &[root, space],
            builtin::issue_list(),
            None,
            json!({ "name": "Bugs", "key": "BUG", "components": ["Sync engine", "Mail gateway"] }),
        );
        held(
            &mut store,
            release,
            &[root, space, list],
            builtin::issue_milestone(),
            Some("open"),
            json!({ "name": "Release 0.3", "due": "2026-12-04" }),
        );
        held(
            &mut store,
            bug,
            &[root, space, list],
            builtin::issue(),
            Some("triage"),
            json!({ "number": 1, "title": "Sync stalls", "milestone": release.to_string() }),
        );
        held(
            &mut store,
            other,
            &[root, space, list],
            builtin::issue(),
            Some("fixed"),
            json!({ "number": 2, "title": "Board cards", "assignee": me.to_string(), "milestone": release.to_string() }),
        );
        held(
            &mut store,
            ObjectId::generate(),
            &[root, space, list, bug],
            builtin::issue_comment(),
            None,
            json!({ "body": { "type": "doc", "content": [] } }),
        );

        let navigation = store.issues_navigation(me).unwrap();
        let [shown] = navigation.lists.as_slice() else {
            panic!("{navigation:?}")
        };
        assert_eq!(shown.space_name.as_deref(), Some("Engineering"));
        assert_eq!((shown.counts.triage, shown.counts.fixed), (1, 1));
        assert_eq!((shown.milestones[0].open, shown.milestones[0].done), (1, 1));
        assert_eq!(
            shown.assigned_to_me, 0,
            "a fixed issue needs nothing of them"
        );
        assert_eq!(shown.unassigned, 1);
        assert_eq!(
            shown.component_counts[0],
            IssueComponentCount {
                name: "Sync engine".into(),
                open: 0
            }
        );

        // Changes made here show before the server has them: a triage that opens the issue,
        // a move to fixed and back, a comment, and an issue filed.
        let triaged = json!({ "issue": bug.to_string(), "base": 1, "severity": "high", "assignee": me.to_string() });
        store.enqueue(act(bug, "issue.update", triaged)).unwrap();
        store
            .enqueue(act(
                other,
                "issue.status",
                json!({ "issue": other.to_string(), "status": "open" }),
            ))
            .unwrap();
        let said = ObjectId::generate();
        store
            .enqueue(act(bug, "comment.post", json!({ "id": said.to_string(), "issue": bug.to_string(), "body": { "type": "doc", "content": [] } })))
            .unwrap();
        let filed = ObjectId::generate();
        store
            .enqueue(act(
                filed,
                "issue.file",
                json!({ "id": filed.to_string(), "list": list.to_string(), "title": "New one" }),
            ))
            .unwrap();

        let all = store
            .issue_list(me, Some(list), &IssueFilter::default())
            .unwrap();
        let keys: Vec<(&str, &str, bool)> = all
            .issues
            .iter()
            .map(|i| (i.key.as_str(), i.status.as_str(), i.pending))
            .collect();
        assert_eq!(
            keys,
            [
                ("BUG", "triage", true),
                ("BUG-2", "open", true),
                ("BUG-1", "open", true)
            ]
        );
        assert_eq!(all.list.unwrap().assigned_to_me, 2);
        let mine = IssueFilter {
            assignee: Some("me".into()),
            statuses: vec!["open".into()],
            ..IssueFilter::default()
        };
        assert_eq!(
            store
                .issue_list(me, Some(list), &mine)
                .unwrap()
                .issues
                .len(),
            2
        );

        let view = store.issue_view(me, bug).unwrap().unwrap();
        assert_eq!(view.issue.severity.as_deref(), Some("high"));
        assert_eq!(view.issue.comments, 2);
        assert!(view.comments[1].pending && view.comments[1].id == said.to_string());
        assert!(
            store
                .issue_view(me, ObjectId::generate())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn only_an_issues_fields_are_passed_on_and_known_values_checked() {
        assert!(fields_of(&json!({ "title": "x", "severity": "high" }), &ISSUE_FIELDS).is_ok());
        assert!(fields_of(&json!({ "number": 4 }), &ISSUE_FIELDS).is_err());
        assert!(fields_of(&json!({ "severity": "urgent" }), &ISSUE_FIELDS).is_err());
        assert!(fields_of(&json!({ "assignee": "bob" }), &ISSUE_FIELDS).is_err());
        assert!(fields_of(&json!({ "assignee": null }), &ISSUE_FIELDS).is_ok());
        assert!(fields_of(&json!({ "status": "done" }), &["status"]).is_err());
        assert!(fields_of(&json!("title"), &ISSUE_FIELDS).is_err());
    }
}
