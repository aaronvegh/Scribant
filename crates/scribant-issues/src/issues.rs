//! Issues (spec 8.11, decision 0104): filing, changing, and moving between statuses, with the
//! people involved told.

use scribant_sdk::{
    Error, Map, NewObject, Object, ObjectId, PrincipalId, Result, Sdk, Value, input, json,
};

use crate::lists::{self, components, key, of_type};
use crate::names::{ISSUE, MILESTONE};

/// An issue's statuses: its lifecycle's states.
const STATUSES: [&str; 5] = ["triage", "open", "progress", "fixed", "wontfix"];

/// The fields `issue.file` and `issue.update` set.
const FIELDS: [&str; 7] = [
    "title",
    "description",
    "severity",
    "component",
    "milestone",
    "assignee",
    "attachments",
];

/// An issue, refusing anything else.
pub(crate) async fn issue(sdk: &Sdk, id: ObjectId) -> Result<Object> {
    of_type(sdk, id, ISSUE, "an issue").await
}

/// The list an issue is in.
async fn list_of(sdk: &Sdk, issue: &Object) -> Result<Object> {
    lists::list(sdk, issue.parent.ok_or(Error::Failed)?).await
}

/// `BUG-142: Sync stalls after the Mac wakes`, as a notification's title says it.
fn headline(list: &Object, issue: &Object) -> String {
    let number = issue
        .body
        .get("number")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let title = issue
        .body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("");
    let text = format!("{}-{number}: {title}", key(list));
    text.chars().take(200).collect::<String>().trim().to_owned()
}

/// A status in words, for a notification.
fn status_words(status: &str) -> &'static str {
    match status {
        "triage" => "Needs triage",
        "open" => "Open",
        "progress" => "In progress",
        "fixed" => "Fixed",
        _ => "Won't fix",
    }
}

fn assignee_of(issue: &Object) -> Option<PrincipalId> {
    issue
        .body
        .get("assignee")
        .and_then(Value::as_str)
        .and_then(|a| a.parse().ok())
}

/// The fields of `input` an issue's body takes, checked against its list. A null clears a
/// field; a field left out is left alone.
async fn fields(sdk: &Sdk, input: &Value, list: &Object) -> Result<Map<String, Value>> {
    let mut patch = Map::new();
    for field in FIELDS {
        if let Some(value) = input.get(field) {
            patch.insert(field.into(), value.clone());
        }
    }
    if let Some(title) = patch.get("title") {
        let title = title.as_str().ok_or_else(|| input::bad("title"))?.trim();
        patch.insert("title".into(), json!(title));
    }
    if let Some(Value::String(component)) = patch.get("component")
        && !components(list).contains(&component.as_str())
    {
        return Err(Error::Refused(format!(
            "`{component}` is not one of this list's components"
        )));
    }
    if let Some(Value::String(milestone)) = patch.get("milestone") {
        let milestone: ObjectId = milestone.parse().map_err(|_| input::bad("milestone"))?;
        let milestone = of_type(sdk, milestone, MILESTONE, "a milestone").await?;
        if milestone.parent != Some(list.id) {
            return Err(Error::Refused("that milestone is in another list".into()));
        }
    }
    if let Some(assignee) = patch.get("assignee")
        && !assignee.is_null()
    {
        let assignee = input::principal(input, "assignee")?;
        let active = sdk
            .directory()
            .people()
            .await?
            .iter()
            .any(|p| p.id == assignee && p.active);
        if !active {
            return Err(Error::Refused(
                "an issue is assigned to an active person".into(),
            ));
        }
    }
    if let Some(Value::Array(files)) = patch.get("attachments")
        && files.is_empty()
    {
        patch.insert("attachments".into(), Value::Null);
    }
    Ok(patch)
}

/// After a change: an issue in triage with a severity and an assignee becomes open, and
/// whoever it was newly assigned to by someone else is told.
async fn settle(
    sdk: &Sdk,
    list: &Object,
    mut issue: Object,
    before: Option<PrincipalId>,
) -> Result<Object> {
    let triaged =
        issue.body.get("severity").is_some_and(|s| !s.is_null()) && assignee_of(&issue).is_some();
    if issue.lifecycle_state.as_deref() == Some("triage") && triaged {
        issue = sdk
            .objects()
            .transition(issue.id, issue.version, "open")
            .await?;
    }
    let now = assignee_of(&issue);
    if let Some(assignee) = now
        && now != before
        && assignee != sdk.context().user
    {
        sdk.notifications()
            .send(
                issue.id,
                &[assignee],
                &headline(list, &issue),
                Some("Assigned to you"),
            )
            .await?;
    }
    Ok(issue)
}

/// `issue.file`: files an issue in a list, in triage. The store numbers it.
pub(crate) async fn file(sdk: &Sdk, input: &Value) -> Result<Value> {
    let list = lists::list(sdk, input::id(input, "list")?).await?;
    if input::optional_text(input, "title")?.is_none_or(|t| t.trim().is_empty()) {
        return Err(Error::Refused("an issue needs a title".into()));
    }
    let mut body = fields(sdk, input, &list).await?;
    body.retain(|_, v| !v.is_null());
    let mut new = NewObject::new(crate::name(ISSUE)?, list.id, Value::Object(body));
    new.id = input::optional_id(input, "id")?;
    let issue = sdk.objects().create(new).await?;
    let issue = settle(sdk, &list, issue, None).await?;
    tracing::debug!(issue = %issue.id, "filed");
    Ok(json!({ "issue": issue }))
}

/// `issue.update`: changes an issue's fields. Needs `edit` on it: its reporter's, an editor's,
/// or its assignee's.
pub(crate) async fn update(sdk: &Sdk, input: &Value) -> Result<Value> {
    let issue = issue(sdk, input::id(input, "issue")?).await?;
    let list = list_of(sdk, &issue).await?;
    let patch = fields(sdk, input, &list).await?;
    if patch.is_empty() {
        return Ok(json!({ "issue": issue }));
    }
    if patch
        .get("title")
        .and_then(Value::as_str)
        .is_some_and(str::is_empty)
    {
        return Err(Error::Refused("an issue needs a title".into()));
    }
    let before = assignee_of(&issue);
    let changed = sdk
        .objects()
        .update(issue.id, input::base(input)?, patch)
        .await?;
    let changed = settle(sdk, &list, changed, before).await?;
    Ok(json!({ "issue": changed }))
}

/// How many times a move is tried when others change the issue under it.
const MOVE_TRIES: usize = 8;

/// `issue.status`: moves an issue to another status, and tells its reporter and assignee.
///
/// A move names no version: it is made to the issue as it is, as a later move replaces an
/// earlier one. When another change gets there between reading the issue and moving it, it is
/// read again and moved again.
pub(crate) async fn status(sdk: &Sdk, input: &Value) -> Result<Value> {
    let id = input::id(input, "issue")?;
    let to = input::text(input, "status")?;
    if !STATUSES.contains(&to) {
        return Err(Error::Refused(
            "`status` is triage, open, progress, fixed or wontfix".into(),
        ));
    }
    let mut tries = 0;
    let (list, moved) = loop {
        let issue = issue(sdk, id).await?;
        if issue.lifecycle_state.as_deref() == Some(to) {
            return Ok(json!({ "issue": issue }));
        }
        let list = list_of(sdk, &issue).await?;
        tries += 1;
        match sdk.objects().transition(issue.id, issue.version, to).await {
            Ok(moved) => break (list, moved),
            Err(Error::Conflict { .. }) if tries < MOVE_TRIES => {}
            Err(error) => return Err(error),
        }
    };
    let mut told: Vec<PrincipalId> = vec![moved.created_by];
    if let Some(assignee) = assignee_of(&moved)
        && assignee != moved.created_by
    {
        told.push(assignee);
    }
    told.retain(|p| *p != sdk.context().user);
    if !told.is_empty() {
        sdk.notifications()
            .send(
                moved.id,
                &told,
                &headline(&list, &moved),
                Some(status_words(to)),
            )
            .await?;
    }
    Ok(json!({ "issue": moved }))
}
