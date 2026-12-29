//! Issues' tools in `scribant mcp` (spec 8.11, decision 0104): the issue lists the member can
//! see, a list's issues by status, assignee and the rest, one issue with its comments and
//! history read as Markdown, and filing, changing, moving and commenting on issues.
//!
//! As with Chat's and Mail's tools, reads come from the device's synced store, changes go
//! through the outbox, and a tool that changes something waits for the server's answer. Issues
//! are named by their key, such as `BUG-142`, and lists by their key, such as `BUG`.

use std::fmt::Write as _;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::schemars::JsonSchema;
use rmcp::{tool, tool_router};
use scribant_client_core::issues::{
    IssueFilter, IssueListEntry, IssueListView, IssueSummary, IssueView, IssuesNavigation,
};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::markdown;
use scribant_client_core::view::{ObjectView, SearchQueryView};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{ChatTools, Outcome, People, fail, person, to_body};

/// The types notifications are about.
const ISSUE: &str = "coldline.issues.issue";
const COMMENT: &str = "coldline.issues.comment";

/// How many issues a list shows when it is not told, and at most.
const DEFAULT_ROWS: usize = 50;
const MAX_ROWS: usize = 500;

// --- Tool inputs ---

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct ListIssues {
    /// The list, by its key such as `BUG` or its id; every list when not given.
    list: Option<String>,
    /// Only these statuses: `triage`, `open`, `progress`, `fixed`, `wontfix`. Every status
    /// when not given.
    #[serde(default)]
    status: Vec<String>,
    /// Only issues assigned to this person, by name; `me` for yours, `none` for unassigned.
    assignee: Option<String>,
    /// Only this severity: `low`, `medium`, `high`, `critical`, or `none`.
    severity: Option<String>,
    /// Only this component of the list's.
    component: Option<String>,
    /// Only this milestone, by name.
    milestone: Option<String>,
    /// Only issues whose title or key holds this text.
    text: Option<String>,
    /// How many to show, newest first; 50 when not given, at most 500.
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct CreateList {
    /// The space it is in, by name or id: everyone who can see the space sees the list.
    space: String,
    /// Its name, such as `Bugs`.
    name: String,
    /// Its key, two to ten capital letters and digits starting with a letter, such as `BUG`:
    /// its issues' keys are this and a number, such as `BUG-142`.
    key: String,
    /// What it is for, in Markdown.
    description: Option<String>,
    /// The parts of the product its issues are sorted by, such as `Sync engine`.
    #[serde(default)]
    components: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct SearchIssues {
    /// The words to find, in titles, descriptions and comments.
    text: String,
    /// Only in this list, by its key such as `BUG` or its id.
    list: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct IssueRef {
    /// The issue, by its key such as `BUG-142`, or its id.
    issue: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct FileIssue {
    /// The list, by its key such as `BUG` or its id.
    list: String,
    /// A short title.
    title: String,
    /// What happens, what should, and how to make it happen, in Markdown.
    description: Option<String>,
    /// `low`, `medium`, `high` or `critical`, if known.
    severity: Option<String>,
    /// One of the list's components.
    component: Option<String>,
    /// A milestone of the list, by name.
    milestone: Option<String>,
    /// Who it is for, by name; `me` for yourself.
    assignee: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct UpdateIssue {
    /// The issue, by its key such as `BUG-142`, or its id.
    issue: String,
    /// A new title.
    title: Option<String>,
    /// A new description, in Markdown, replacing the old one.
    description: Option<String>,
    /// `low`, `medium`, `high`, `critical`, or `none` to clear it.
    severity: Option<String>,
    /// One of the list's components, or `none` to clear it.
    component: Option<String>,
    /// A milestone of the list by name, or `none` to clear it.
    milestone: Option<String>,
    /// Who it is for, by name; `me` for yourself, `none` to unassign it.
    assignee: Option<String>,
    /// Moves it to `triage`, `open`, `progress`, `fixed` or `wontfix`.
    status: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub(super) struct CommentIssue {
    /// The issue, by its key such as `BUG-142`, or its id.
    issue: String,
    /// The comment, in Markdown, with @Name mentions.
    text: String,
}

// --- Tools ---

#[tool_router(router = issues_router, vis = "pub(super)")]
impl ChatTools {
    #[tool(
        description = "The issue lists you can see, by space: each one's key (such as `BUG`), components, milestones, and how many of its issues are in each status. Also the spaces a new list can go in."
    )]
    async fn issue_lists(&self) -> Outcome {
        self.ready().await?;
        let nav = self.issues_navigation().await?;
        let mut out = String::new();
        if nav.lists.is_empty() {
            out.push_str("You can see no issue lists.\n");
        }
        for list in &nav.lists {
            let c = &list.counts;
            let _ = writeln!(
                out,
                "{} — {} in {} (id {})\n  {} to triage, {} open, {} in progress, {} fixed, {} won't fix; {} assigned to you",
                list.key,
                list.name,
                list.space_name.as_deref().unwrap_or("a space"),
                list.id,
                c.triage,
                c.open,
                c.progress,
                c.fixed,
                c.wontfix,
                list.assigned_to_me,
            );
            if !list.components.is_empty() {
                let _ = writeln!(out, "  Components: {}", list.components.join(", "));
            }
            for m in &list.milestones {
                let _ = writeln!(
                    out,
                    "  Milestone {}{}{}: {} open, {} done",
                    m.name,
                    m.due
                        .as_deref()
                        .map(|d| format!(", due {d}"))
                        .unwrap_or_default(),
                    if m.closed { ", closed" } else { "" },
                    m.open,
                    m.done,
                );
            }
        }
        let spaces: Vec<&str> = nav.spaces.iter().map(|s| s.name.as_str()).collect();
        let _ = writeln!(out, "Spaces: {}", spaces.join(", "));
        Ok(out)
    }

    #[tool(
        description = "Makes an issue list in a space, such as Bugs with the key BUG. You need to be able to contribute in the space."
    )]
    async fn create_issue_list(&self, Parameters(input): Parameters<CreateList>) -> Outcome {
        self.ready().await?;
        let spaces = self.issues_navigation().await?.spaces;
        let wanted = input.space.trim();
        let space = spaces
            .iter()
            .find(|s| s.id == wanted || s.name.eq_ignore_ascii_case(wanted))
            .ok_or_else(|| {
                format!(
                    "no space {wanted:?} that you can see; spaces are {}",
                    spaces
                        .iter()
                        .map(|s| s.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        let id = self
            .account
            .create_issue_list(
                &space.id,
                input.name.trim(),
                input.key.trim(),
                input.description,
                input.components,
            )
            .await
            .map_err(fail)?;
        self.settled(&id).await?;
        let nav = self.issues_navigation().await?;
        let list = list_named(&nav, &id)?;
        Ok(format!(
            "Made {} — {} in {} (id {}).",
            list.key, list.name, space.name, list.id
        ))
    }

    #[tool(
        description = "Lists issues, newest first: one list's or every list's, by status, assignee, severity, component, milestone or text. Each shows its key, status, severity, assignee and title."
    )]
    async fn list_issues(&self, Parameters(input): Parameters<ListIssues>) -> Outcome {
        let people = self.ready().await?;
        let nav = self.issues_navigation().await?;
        let list = input
            .list
            .as_deref()
            .map(|l| list_named(&nav, l))
            .transpose()?;
        let milestone = match (&input.milestone, list) {
            (None, _) => None,
            (Some(name), Some(list)) => Some(milestone_named(list, name)?),
            (Some(_), None) => return Err("a milestone is chosen within a `list`".into()),
        };
        let assignee = match input.assignee.as_deref().map(str::trim) {
            None => None,
            Some(a) if a.eq_ignore_ascii_case("me") => Some("me".to_owned()),
            Some(a) if a.eq_ignore_ascii_case("none") => Some("none".to_owned()),
            Some(a) => Some(person(&people, a)?),
        };
        let filter = IssueFilter {
            statuses: input
                .status
                .iter()
                .map(|s| s.trim().to_lowercase())
                .collect(),
            assignee,
            severity: input.severity.map(|s| s.trim().to_lowercase()),
            component: input.component,
            milestone,
            text: input.text,
            // Claude's tools list every fixed issue asked for, not a board's recent ones.
            fixed_since: None,
        };
        let view = self.issue_list(list.map(|l| l.id.clone()), filter).await?;
        let limit = input.limit.unwrap_or(DEFAULT_ROWS).clamp(1, MAX_ROWS);
        if view.issues.is_empty() {
            return Ok("No issues match.".into());
        }
        let mut out = String::new();
        for issue in view.issues.iter().take(limit) {
            let _ = writeln!(out, "{}", issue_line(issue, &people, &nav));
        }
        if view.issues.len() > limit {
            let _ = writeln!(
                out,
                "…and {} more; raise `limit` or narrow the filter.",
                view.issues.len() - limit
            );
        }
        Ok(out)
    }

    #[tool(
        description = "Searches issues' titles and descriptions and their comments, best first. Each hit names its issue's key, for `read_issue`."
    )]
    async fn search_issues(&self, Parameters(input): Parameters<SearchIssues>) -> Outcome {
        self.ready().await?;
        let nav = self.issues_navigation().await?;
        let within = input
            .list
            .as_deref()
            .map(|l| list_named(&nav, l).map(|l| l.id.clone()))
            .transpose()?;
        let query = SearchQueryView {
            text: input.text,
            types: vec![ISSUE.into(), COMMENT.into()],
            within,
            ..SearchQueryView::default()
        };
        let page = self.account.search(query, 0, 25).await.map_err(fail)?;
        if page.hits.is_empty() {
            return Ok("Nothing found.".into());
        }
        let all = self.issue_list(None, IssueFilter::default()).await?;
        let mut out = String::new();
        for hit in &page.hits {
            let snippet: String = hit.snippet.iter().map(|s| s.text.as_str()).collect();
            let (what, issue) = if hit.type_name == COMMENT {
                ("a comment on", hit.parent.as_deref().unwrap_or(""))
            } else {
                ("", hit.id.as_str())
            };
            let named = all.issues.iter().find(|i| i.id == issue).map_or_else(
                || format!("issue {issue}"),
                |i| format!("{} {:?}", i.key, i.title),
            );
            let _ = writeln!(
                out,
                "- {what}{}{named}: {}",
                if what.is_empty() { "" } else { " " },
                snippet.replace('\n', " ")
            );
        }
        Ok(out)
    }

    #[tool(
        description = "Reads an issue: its fields, its description and comments as Markdown, the support tickets that report it and how many customers wait on it, and the history of its changes."
    )]
    async fn read_issue(&self, Parameters(input): Parameters<IssueRef>) -> Outcome {
        let people = self.ready().await?;
        let nav = self.issues_navigation().await?;
        let id = self.issue_id(&input.issue).await?;
        let view = self.issue_view(&id).await?;
        let mut out = issue_text(&view, &people, &nav);
        if !view.reports.is_empty() {
            // Customers are outside contacts, named as Mail names them.
            let ids: Vec<String> = view
                .reports
                .iter()
                .filter_map(|r| r.customer.clone())
                .collect();
            let contacts = self.account.contacts(&ids).await.unwrap_or_default();
            let customer = |id: &str| {
                contacts.iter().find(|c| c.id == id).map_or_else(
                    || people.name(id),
                    |c| match &c.name {
                        Some(name) => format!("{name} <{}>", c.address),
                        None => c.address.clone(),
                    },
                )
            };
            let _ = writeln!(
                out,
                "\n## Reported by customers\n{} waiting on it.",
                match view.waiting {
                    1 => "1 customer is".to_owned(),
                    n => format!("{n} customers are"),
                }
            );
            for r in &view.reports {
                let who = r
                    .customer
                    .as_deref()
                    .map_or_else(|| "a customer".to_owned(), customer);
                let _ = writeln!(
                    out,
                    "- {} from {who}: {}",
                    r.ticket,
                    ticket_status_words(&r.status)
                );
            }
        }
        // The history needs the server; without it, the issue is still worth reading.
        if let Ok(history) = self.account.issue_history(&id).await {
            let _ = writeln!(out, "\n## History");
            for change in history {
                let _ = writeln!(
                    out,
                    "- {} — {} by {}: {}",
                    change.at,
                    change.change,
                    people.name(&change.by),
                    change.changes
                );
            }
        }
        Ok(out)
    }

    #[tool(
        description = "Files an issue in a list. It starts in triage, and opens once it has both a severity and an assignee. Write the description in Markdown."
    )]
    async fn file_issue(&self, Parameters(input): Parameters<FileIssue>) -> Outcome {
        let people = self.ready().await?;
        let nav = self.issues_navigation().await?;
        let list = list_named(&nav, &input.list)?;
        let mut fields = Map::new();
        fields.insert("title".into(), json!(input.title.trim()));
        if let Some(text) = &input.description {
            fields.insert("description".into(), to_body(text, &people)?);
        }
        if let Some(severity) = &input.severity {
            fields.insert("severity".into(), json!(severity.trim().to_lowercase()));
        }
        if let Some(component) = &input.component {
            fields.insert("component".into(), json!(component_named(list, component)?));
        }
        if let Some(milestone) = &input.milestone {
            fields.insert("milestone".into(), json!(milestone_named(list, milestone)?));
        }
        if let Some(assignee) = &input.assignee {
            fields.insert("assignee".into(), json!(someone(&people, assignee)?));
        }
        let id = self
            .account
            .file_issue(&list.id, &Value::Object(fields))
            .await
            .map_err(fail)?;
        self.settled(&id).await?;
        let view = self.issue_view(&id).await?;
        Ok(format!(
            "Filed {}.\n{}",
            view.issue.key,
            issue_line(&view.issue, &people, &nav)
        ))
    }

    #[tool(
        description = "Changes an issue: its title, description, severity, component, milestone or assignee (`none` clears one), and moves it to another status. You may change your own issues and those assigned to you; editors of the list may change any."
    )]
    async fn update_issue(&self, Parameters(input): Parameters<UpdateIssue>) -> Outcome {
        let people = self.ready().await?;
        let nav = self.issues_navigation().await?;
        let id = self.issue_id(&input.issue).await?;
        let view = self.issue_view(&id).await?;
        let list = nav
            .lists
            .iter()
            .find(|l| l.id == view.issue.list)
            .ok_or("its list could not be read")?;
        let none = |v: &str| v.trim().eq_ignore_ascii_case("none");
        let mut fields = Map::new();
        if let Some(title) = &input.title {
            fields.insert("title".into(), json!(title.trim()));
        }
        if let Some(text) = &input.description {
            fields.insert("description".into(), to_body(text, &people)?);
        }
        if let Some(severity) = &input.severity {
            let value = if none(severity) {
                Value::Null
            } else {
                json!(severity.trim().to_lowercase())
            };
            fields.insert("severity".into(), value);
        }
        if let Some(component) = &input.component {
            let value = if none(component) {
                Value::Null
            } else {
                json!(component_named(list, component)?)
            };
            fields.insert("component".into(), value);
        }
        if let Some(milestone) = &input.milestone {
            let value = if none(milestone) {
                Value::Null
            } else {
                json!(milestone_named(list, milestone)?)
            };
            fields.insert("milestone".into(), value);
        }
        if let Some(assignee) = &input.assignee {
            let value = if none(assignee) {
                Value::Null
            } else {
                json!(someone(&people, assignee)?)
            };
            fields.insert("assignee".into(), value);
        }
        if fields.is_empty() && input.status.is_none() {
            return Err("nothing to change: give a field or a `status`".into());
        }
        if !fields.is_empty() {
            self.account
                .update_issue(&id, &Value::Object(fields))
                .await
                .map_err(fail)?;
        }
        if let Some(status) = &input.status {
            self.account
                .set_issue_status(&id, &status.trim().to_lowercase())
                .await
                .map_err(fail)?;
        }
        self.settled(&id).await?;
        let view = self.issue_view(&id).await?;
        Ok(format!(
            "Changed.\n{}",
            issue_line(&view.issue, &people, &nav)
        ))
    }

    #[tool(
        description = "Comments on an issue, in Markdown with @Name mentions. Anyone who may contribute to its list, and its assignee, may comment."
    )]
    async fn comment_issue(&self, Parameters(input): Parameters<CommentIssue>) -> Outcome {
        let people = self.ready().await?;
        let id = self.issue_id(&input.issue).await?;
        let body = to_body(&input.text, &people)?;
        let comment = self
            .account
            .post_issue_comment(&id, body, &[])
            .await
            .map_err(fail)?;
        self.settled(&id).await?;
        Ok(format!("Commented (comment {comment})."))
    }
}

// --- Helpers on the account ---

impl ChatTools {
    async fn issues_navigation(&self) -> Result<IssuesNavigation, String> {
        match self
            .account
            .read(LiveQuery::IssuesNavigation)
            .await
            .map_err(fail)?
        {
            LiveResult::IssuesNavigation(nav) => Ok(nav),
            _ => Err("the issue lists could not be read".into()),
        }
    }

    async fn issue_list(
        &self,
        list: Option<String>,
        filter: IssueFilter,
    ) -> Result<IssueListView, String> {
        match self
            .account
            .read(LiveQuery::IssueList { list, filter })
            .await
            .map_err(fail)?
        {
            LiveResult::IssueList(view) => Ok(view),
            _ => Err("the issues could not be read".into()),
        }
    }

    async fn issue_view(&self, id: &str) -> Result<IssueView, String> {
        match self
            .account
            .read(LiveQuery::Issue {
                issue: id.to_owned(),
            })
            .await
            .map_err(fail)?
        {
            LiveResult::Issue(Some(view)) => Ok(*view),
            _ => Err(format!("no issue {id} that you can see")),
        }
    }

    /// For a notification about an issue or a comment on one: the issue's key and title.
    pub(super) async fn issue_of(&self, object: &ObjectView) -> Option<String> {
        let issue = match object.type_name.as_str() {
            ISSUE => object.id.clone(),
            COMMENT => object.parent.clone()?,
            _ => return None,
        };
        let view = self.issue_view(&issue).await.ok()?;
        Some(format!("{} {:?}", view.issue.key, view.issue.title))
    }

    /// The id of the issue `name` names: its key, such as `BUG-142`, or its id.
    async fn issue_id(&self, name: &str) -> Result<String, String> {
        let wanted = name.trim();
        let all = self.issue_list(None, IssueFilter::default()).await?;
        all.issues
            .iter()
            .find(|i| i.id == wanted || i.key.eq_ignore_ascii_case(wanted))
            .map(|i| i.id.clone())
            .ok_or_else(|| {
                format!("no issue {wanted:?} that you can see; `list_issues` lists them")
            })
    }
}

// --- Naming ---

fn list_named<'n>(nav: &'n IssuesNavigation, name: &str) -> Result<&'n IssueListEntry, String> {
    let wanted = name.trim();
    let found: Vec<&IssueListEntry> = nav
        .lists
        .iter()
        .filter(|l| {
            l.id == wanted
                || l.key.eq_ignore_ascii_case(wanted)
                || l.name.eq_ignore_ascii_case(wanted)
        })
        .collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err(format!(
            "no issue list {wanted:?} that you can see; `issue_lists` lists them"
        )),
        _ => Err(format!(
            "more than one list is called {wanted:?}; use its id from `issue_lists`"
        )),
    }
}

fn milestone_named(list: &IssueListEntry, name: &str) -> Result<String, String> {
    let wanted = name.trim();
    list.milestones
        .iter()
        .find(|m| m.id == wanted || m.name.eq_ignore_ascii_case(wanted))
        .map(|m| m.id.clone())
        .ok_or_else(|| format!("{} has no milestone {wanted:?}", list.key))
}

fn component_named(list: &IssueListEntry, name: &str) -> Result<String, String> {
    let wanted = name.trim();
    list.components
        .iter()
        .find(|c| c.eq_ignore_ascii_case(wanted))
        .cloned()
        .ok_or_else(|| {
            format!(
                "{} has no component {wanted:?}; it has {}",
                list.key,
                if list.components.is_empty() {
                    "none".to_owned()
                } else {
                    list.components.join(", ")
                }
            )
        })
}

/// A person by name, or `me`.
fn someone(people: &People, name: &str) -> Result<String, String> {
    if name.trim().eq_ignore_ascii_case("me") {
        Ok(people.me.clone())
    } else {
        person(people, name)
    }
}

// --- Formatting ---

fn status_words(status: &str) -> &str {
    match status {
        "triage" => "needs triage",
        "open" => "open",
        "progress" => "in progress",
        "fixed" => "fixed",
        "wontfix" => "won't fix",
        other => other,
    }
}

/// A support ticket's status in words.
fn ticket_status_words(status: &str) -> &str {
    match status {
        "waiting" => "waiting on the customer",
        other => other,
    }
}

fn milestone_name<'n>(nav: &'n IssuesNavigation, issue: &IssueSummary) -> Option<&'n str> {
    let id = issue.milestone.as_deref()?;
    nav.lists
        .iter()
        .flat_map(|l| &l.milestones)
        .find(|m| m.id == id)
        .map(|m| m.name.as_str())
}

fn issue_line(issue: &IssueSummary, people: &People, nav: &IssuesNavigation) -> String {
    let mut line = format!(
        "{} [{}{}] {}",
        if issue.number.is_some() {
            issue.key.clone()
        } else {
            format!("{} (not yet numbered)", issue.key)
        },
        status_words(&issue.status),
        issue
            .severity
            .as_deref()
            .map(|s| format!(", {s}"))
            .unwrap_or_default(),
        issue.title,
    );
    match &issue.assignee {
        Some(a) => {
            let _ = write!(line, " — {}", people.name(a));
        }
        None => line.push_str(" — unassigned"),
    }
    if let Some(c) = &issue.component {
        let _ = write!(line, " · {c}");
    }
    if let Some(m) = milestone_name(nav, issue) {
        let _ = write!(line, " · {m}");
    }
    if issue.comments > 0 {
        let _ = write!(line, " · {} comments", issue.comments);
    }
    if issue.pending {
        line.push_str(" (not yet sent)");
    }
    line
}

fn issue_text(view: &IssueView, people: &People, nav: &IssuesNavigation) -> String {
    let issue = &view.issue;
    let name = |id: &str| Some(people.name(id));
    let mut out = format!("# {}: {}\n", issue.key, issue.title);
    let _ = writeln!(out, "Status: {}", status_words(&issue.status));
    let _ = writeln!(
        out,
        "Severity: {}",
        issue.severity.as_deref().unwrap_or("not set")
    );
    let _ = writeln!(
        out,
        "Assignee: {}",
        issue
            .assignee
            .as_deref()
            .map_or_else(|| "nobody".to_owned(), |a| people.name(a))
    );
    let _ = writeln!(out, "Reporter: {}", people.name(&issue.reporter));
    if let Some(c) = &issue.component {
        let _ = writeln!(out, "Component: {c}");
    }
    if let Some(m) = milestone_name(nav, issue) {
        let _ = writeln!(out, "Milestone: {m}");
    }
    let _ = writeln!(
        out,
        "Filed: {}; last changed {}",
        issue.created_at, issue.modified_at
    );
    if !view.attachments.is_empty() {
        let files: Vec<String> = view
            .attachments
            .iter()
            .map(|a| a.name.clone().unwrap_or_else(|| a.id.clone()))
            .collect();
        let _ = writeln!(out, "Files: {}", files.join(", "));
    }
    if let Some(description) = &view.description {
        let _ = writeln!(out, "\n{}", markdown::to_markdown(description, &name));
    }
    if !view.comments.is_empty() {
        let _ = writeln!(out, "\n## Comments");
        for c in &view.comments {
            let text = c
                .body
                .as_ref()
                .map(|b| markdown::to_markdown(b, &name))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "\n**{}**, {}{} (comment {}):\n{}",
                people.name(&c.author),
                c.created_at,
                if c.edited { ", edited" } else { "" },
                c.id,
                text.trim_end()
            );
        }
    }
    out
}
