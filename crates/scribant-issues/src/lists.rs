//! Issue lists and their milestones (decision 0104): making and changing them.

use scribant_sdk::{Error, Map, NewObject, Object, Result, Sdk, Value, input, json};

use crate::names::{LIST, MILESTONE};

/// The most components a list has.
const MOST_COMPONENTS: usize = 50;

/// An object of `type_name`, refusing anything else as `what`.
pub(crate) async fn of_type(
    sdk: &Sdk,
    id: scribant_sdk::ObjectId,
    type_name: &str,
    what: &str,
) -> Result<Object> {
    let object = sdk.objects().get(id).await?;
    if object.type_ref.name.as_str() != type_name {
        return Err(Error::Refused(format!("this is not {what}")));
    }
    Ok(object)
}

/// An issue list, refusing anything else.
pub(crate) async fn list(sdk: &Sdk, id: scribant_sdk::ObjectId) -> Result<Object> {
    of_type(sdk, id, LIST, "an issue list").await
}

/// A list's key, such as `BUG`.
pub(crate) fn key(list: &Object) -> &str {
    list.body.get("key").and_then(Value::as_str).unwrap_or("")
}

/// A list's components, by name.
pub(crate) fn components(list: &Object) -> Vec<&str> {
    list.body
        .get("components")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// The components given, trimmed, each once, in order; at most fifty.
fn components_of(input: &Value) -> Result<Option<Value>> {
    let Some(given) = input.get("components") else {
        return Ok(None);
    };
    if given.is_null() {
        return Ok(Some(Value::Null));
    }
    let names = given.as_array().ok_or_else(|| input::bad("components"))?;
    let mut kept: Vec<String> = Vec::new();
    for name in names {
        let name = name
            .as_str()
            .ok_or_else(|| input::bad("components"))?
            .trim();
        if name.is_empty() {
            return Err(Error::Refused("a component needs a name".into()));
        }
        if !kept.iter().any(|k| k == name) {
            kept.push(name.to_owned());
        }
    }
    if kept.len() > MOST_COMPONENTS {
        return Err(Error::Refused(format!(
            "a list has at most {MOST_COMPONENTS} components"
        )));
    }
    Ok(Some(if kept.is_empty() {
        Value::Null
    } else {
        json!(kept)
    }))
}

/// A key as given: upper-cased, so `bug` is `BUG`. The type checks its form.
fn key_of(input: &Value) -> Result<Option<String>> {
    Ok(input::optional_text(input, "key")?.map(|k| k.trim().to_uppercase()))
}

/// `list.create`: makes an issue list in a space, which inherits the space's access.
pub(crate) async fn create(sdk: &Sdk, input: &Value) -> Result<Value> {
    let space = input::id(input, "space")?;
    let mut body = Map::new();
    body.insert("name".into(), json!(input::text(input, "name")?.trim()));
    body.insert(
        "key".into(),
        json!(key_of(input)?.ok_or_else(|| input::bad("key"))?),
    );
    if let Some(text) = input::optional_text(input, "description")? {
        body.insert("description".into(), json!(text));
    }
    if let Some(components) = components_of(input)?
        && !components.is_null()
    {
        body.insert("components".into(), components);
    }
    let mut new = NewObject::new(crate::name(LIST)?, space, Value::Object(body));
    new.id = input::optional_id(input, "id")?;
    let list = sdk.objects().create(new).await?;
    Ok(json!({ "list": list }))
}

/// `list.update`: changes a list's name, key, description or components.
pub(crate) async fn update(sdk: &Sdk, input: &Value) -> Result<Value> {
    let list = list(sdk, input::id(input, "list")?).await?;
    let mut patch = Map::new();
    if let Some(name) = input::optional_text(input, "name")? {
        patch.insert("name".into(), json!(name.trim()));
    }
    if let Some(key) = key_of(input)? {
        patch.insert("key".into(), json!(key));
    }
    if let Some(description) = input.get("description") {
        patch.insert("description".into(), description.clone());
    }
    if let Some(components) = components_of(input)? {
        patch.insert("components".into(), components);
    }
    let changed = sdk
        .objects()
        .update(list.id, input::base(input)?, patch)
        .await?;
    Ok(json!({ "list": changed }))
}

/// `milestone.create`: makes a milestone in a list.
pub(crate) async fn create_milestone(sdk: &Sdk, input: &Value) -> Result<Value> {
    let list = list(sdk, input::id(input, "list")?).await?;
    let mut body = Map::new();
    body.insert("name".into(), json!(input::text(input, "name")?.trim()));
    if let Some(due) = input::optional_text(input, "due")? {
        body.insert("due".into(), json!(due));
    }
    let mut new = NewObject::new(crate::name(MILESTONE)?, list.id, Value::Object(body));
    new.id = input::optional_id(input, "id")?;
    let milestone = sdk.objects().create(new).await?;
    Ok(json!({ "milestone": milestone }))
}

/// `milestone.update`: changes a milestone's name or due date, or closes or reopens it.
pub(crate) async fn update_milestone(sdk: &Sdk, input: &Value) -> Result<Value> {
    let mut milestone = of_type(
        sdk,
        input::id(input, "milestone")?,
        MILESTONE,
        "a milestone",
    )
    .await?;
    let mut base = input::base(input)?;
    let mut patch = Map::new();
    if let Some(name) = input::optional_text(input, "name")? {
        patch.insert("name".into(), json!(name.trim()));
    }
    if let Some(due) = input.get("due") {
        patch.insert("due".into(), due.clone());
    }
    if !patch.is_empty() {
        milestone = sdk.objects().update(milestone.id, base, patch).await?;
        base = milestone.version;
    }
    if let Some(closed) = input::optional_bool(input, "closed")? {
        let to = if closed { "closed" } else { "open" };
        if milestone.lifecycle_state.as_deref() != Some(to) {
            milestone = sdk.objects().transition(milestone.id, base, to).await?;
        }
    }
    Ok(json!({ "milestone": milestone }))
}
