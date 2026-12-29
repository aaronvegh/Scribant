//! Channels: making and changing them, archiving, joining and leaving, adding people to private
//! ones and naming posters in announcement ones (spec 8.2, decisions 0052, 0053 and 0059).

use scribant_sdk::{
    Error, Filter, Map, NewObject, Object, ObjectId, Query, Result, RoleName, Sdk, Value, json,
};

use crate::messages::{notice, writable};
use crate::names::{CHANNEL, CONTRIBUTOR, MANAGER, MEMBERSHIP, POSTER};
use scribant_sdk::input;

/// A channel, refusing anything else.
async fn channel(sdk: &Sdk, input: &Value) -> Result<Object> {
    let channel = sdk.objects().get(input::id(input, "channel")?).await?;
    if channel.type_ref.name.as_str() != CHANNEL {
        return Err(Error::Refused("this is not a channel".into()));
    }
    Ok(channel)
}

fn kind(channel: &Object) -> &str {
    channel
        .body
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("open")
}

/// Refuses `what` on the org's #home channel, which every member is in and which stays open
/// (decision 0061).
async fn not_home(sdk: &Sdk, channel: &Object, what: &str) -> Result<()> {
    if sdk
        .directory()
        .home()
        .await?
        .is_some_and(|home| home.channel == channel.id)
    {
        return Err(Error::Refused(format!(
            "#home is where everyone in the org is: nobody can {what} it"
        )));
    }
    Ok(())
}

/// Whether the user has joined `channel`.
async fn joined(sdk: &Sdk, channel: &Object) -> Result<bool> {
    let user = sdk.context().user;
    Ok(sdk
        .annotations()
        .on(channel.id)
        .await?
        .iter()
        .any(|a| a.kind.as_str() == MEMBERSHIP && a.holder == Some(user)))
}

/// Refuses `name` when another channel in `space` the user can see already has it, whatever
/// its case, archived ones included (POL-4). Private channels the user is not in are not seen,
/// so the refusal tells nothing of them.
async fn name_free(sdk: &Sdk, space: ObjectId, name: &str, except: Option<ObjectId>) -> Result<()> {
    let wanted = name.trim().to_lowercase();
    let mut query = Query::new(crate::name(CHANNEL)?).filter(Filter::Inside(space));
    loop {
        let page = sdk.objects().query(query.clone()).await?;
        let taken = page.items.iter().any(|c| {
            Some(c.id) != except
                && c.parent == Some(space)
                && c.body
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|n| n.trim().to_lowercase() == wanted)
        });
        if taken {
            return Err(Error::Refused(format!(
                "this space already has a channel called #{}",
                name.trim()
            )));
        }
        match page.next {
            Some(next) => query.after = Some(next),
            None => return Ok(()),
        }
    }
}

/// `channel.create`: makes a channel in a space. An open channel inherits the space's grants,
/// a private one stops inheritance, and an announcement channel caps what it inherits at
/// Commenter (decision 0052). Its creator owns it and joins it, and manages a private or
/// announcement channel.
pub(crate) async fn create(sdk: &Sdk, input: &Value) -> Result<Value> {
    let space = input::id(input, "space")?;
    let kind = input::text(input, "kind")?;
    let name = input::text(input, "name")?;
    name_free(sdk, space, name, None).await?;
    let mut body = Map::new();
    body.insert("name".into(), json!(name));
    body.insert("kind".into(), json!(kind));
    for field in ["topic", "description"] {
        if let Some(text) = input::optional_text(input, field)? {
            body.insert(field.into(), json!(text));
        }
    }
    let mut new = NewObject::new(crate::name(CHANNEL)?, space, Value::Object(body));
    new.id = input::optional_id(input, "id")?;
    match kind {
        "open" => {}
        "private" => new.inherits = false,
        "announcement" => new.inherits_capped = true,
        _ => {
            return Err(Error::Refused(
                "`kind` is open, private or announcement".into(),
            ));
        }
    }
    let channel = sdk.objects().create(new).await?;
    if kind != "open" {
        // Owning the channel gives its creator the channel alone, and nothing inherited from
        // the space reaches inside a private one, or past Commenter in an announcement one: so
        // they manage it, to read and run what is posted there (decision 0053).
        let manager: RoleName = MANAGER.parse().map_err(|_| Error::Failed)?;
        sdk.grants()
            .grant(channel.id, sdk.context().user, &manager, None, None)
            .await?;
    }
    sdk.annotations()
        .set(channel.id, &crate::name(MEMBERSHIP)?, "", json!({}))
        .await?;
    notice(sdk, channel.id, "created", None, None).await?;
    Ok(json!({ "channel": channel }))
}

/// `channel.update`: changes a channel's name, topic, description or `mention_all`. Its kind
/// is fixed. A new name or topic is told in a notice.
pub(crate) async fn update(sdk: &Sdk, input: &Value) -> Result<Value> {
    let channel = channel(sdk, input).await?;
    writable(&channel)?;
    if input.get("kind").is_some() {
        return Err(Error::Refused(
            "a channel's kind is fixed when it is made".into(),
        ));
    }
    let mut patch = Map::new();
    for field in ["name", "topic", "description"] {
        match input.get(field) {
            None => {}
            Some(Value::Null) if field != "name" => {
                patch.insert(field.into(), Value::Null);
            }
            Some(_) => {
                patch.insert(field.into(), json!(input::text(input, field)?));
            }
        }
    }
    if let Some(on) = input::optional_bool(input, "mention_all")? {
        patch.insert("mention_all".into(), json!(on));
    }
    let renamed = patch
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| channel.body.get("name").and_then(Value::as_str) != Some(*n))
        .map(str::to_owned);
    if let (Some(name), Some(space)) = (&renamed, channel.parent) {
        name_free(sdk, space, name, Some(channel.id)).await?;
    }
    let topic = patch
        .get("topic")
        .filter(|t| channel.body.get("topic").unwrap_or(&Value::Null) != *t)
        .map(|t| t.as_str().unwrap_or_default().to_owned());
    let updated = sdk
        .objects()
        .update(channel.id, input::base(input)?, patch)
        .await?;
    if let Some(name) = renamed {
        notice(sdk, channel.id, "renamed", None, Some(&name)).await?;
    }
    if let Some(topic) = topic {
        notice(sdk, channel.id, "topic", None, Some(&topic)).await?;
    }
    Ok(json!({ "channel": updated }))
}

/// `channel.archive` and `channel.unarchive`. An archived channel is read-only and stays
/// searchable (spec 8.2). The notice goes in while the channel can still take it.
pub(crate) async fn archive(sdk: &Sdk, input: &Value, archiving: bool) -> Result<Value> {
    let channel = channel(sdk, input).await?;
    let base = input::base(input)?;
    let (to, word) = if archiving {
        ("archived", "archived")
    } else {
        ("active", "unarchived")
    };
    if channel.lifecycle_state.as_deref() == Some(to) {
        return Ok(json!({ "channel": channel }));
    }
    if archiving {
        not_home(sdk, &channel, "archive").await?;
    }
    // Checked before the notice, so that someone who may not archive posts nothing.
    if !sdk.objects().verbs(channel.id).await?.contains("edit") {
        return Err(Error::Denied {
            action: "edit".into(),
        });
    }
    if archiving {
        notice(sdk, channel.id, word, None, None).await?;
    }
    let moved = sdk.objects().transition(channel.id, base, to).await?;
    if !archiving {
        notice(sdk, channel.id, word, None, None).await?;
    }
    Ok(json!({ "channel": moved }))
}

/// `channel.join`: puts the channel in the user's list and lets it notify them. It changes no
/// permission: they must already be able to view it (spec 8.2). The "joined" notice is posted
/// as the user, so only where they may post: a reader joining an announcement channel joins
/// quietly.
pub(crate) async fn join(sdk: &Sdk, input: &Value) -> Result<Value> {
    let channel = channel(sdk, input).await?;
    writable(&channel)?;
    if !joined(sdk, &channel).await? {
        sdk.annotations()
            .set(channel.id, &crate::name(MEMBERSHIP)?, "", json!({}))
            .await?;
        if may_post_in(sdk, &channel).await? {
            notice(sdk, channel.id, "joined", Some(sdk.context().user), None).await?;
        }
    }
    Ok(json!({ "channel": channel.id }))
}

/// `channel.leave`: takes it out of the user's list. In an open or announcement channel their
/// access is unchanged, and they may join again. In a private channel, where being added is
/// being in it, leaving gives up their place: the grants they hold on it themselves are revoked,
/// and someone who manages it must add them back. Someone in a private channel only through a
/// group cannot leave it alone (decision 0062). Leaving works in an archived channel too,
/// without a notice. Nobody leaves #home (decision 0061).
pub(crate) async fn leave(sdk: &Sdk, input: &Value) -> Result<Value> {
    let channel = channel(sdk, input).await?;
    not_home(sdk, &channel, "leave").await?;
    let me = sdk.context().user;
    let private = kind(&channel) == "private";
    let places: Vec<_> = if private {
        sdk.grants()
            .list(channel.id)
            .await?
            .into_iter()
            .filter(|g| g.principal == me && g.field.is_none())
            .collect()
    } else {
        Vec::new()
    };
    if private && places.is_empty() {
        return Err(Error::Refused(
            "you are in this channel through a group; someone who manages it can remove the group"
                .into(),
        ));
    }
    // The notice first, while they may still post; then their place.
    let was_joined = joined(sdk, &channel).await?;
    if (was_joined || private) && writable(&channel).is_ok() && may_post_in(sdk, &channel).await? {
        notice(sdk, channel.id, "left", Some(me), None).await?;
    }
    if was_joined {
        sdk.annotations()
            .clear(channel.id, &crate::name(MEMBERSHIP)?, "", None)
            .await?;
    }
    for place in &places {
        sdk.grants().revoke(channel.id, place.id).await?;
    }
    Ok(json!({ "channel": channel.id }))
}

/// Whether the user may post in `channel`, and so post a notice there as themselves.
async fn may_post_in(sdk: &Sdk, channel: &Object) -> Result<bool> {
    Ok(sdk
        .objects()
        .verbs(channel.id)
        .await?
        .contains("create_child"))
}

/// A private channel that can be changed, for adding or removing people.
/// A channel people are added to, with the role that adds them: a place in a private channel,
/// as Contributor, or the right to post in an announcement channel, as Channel poster.
async fn adding(sdk: &Sdk, input: &Value) -> Result<(Object, &'static str)> {
    let channel = channel(sdk, input).await?;
    writable(&channel)?;
    match kind(&channel) {
        "private" => Ok((channel, CONTRIBUTOR)),
        "announcement" => Ok((channel, POSTER)),
        _ => Err(Error::Refused(
            "people are added to private channels, and posters to announcement channels; \
             others are open to join"
                .into(),
        )),
    }
}

/// `channel.add`: gives a person or group a place in a private channel, as Contributor, or
/// lets them post in an announcement channel, as Channel poster (spec 8.2, decision 0059).
/// Needs `share` on it, as any grant does. Adding someone to a private channel is told in a
/// notice; naming a poster is not, as it changes who posts, not who is there.
pub(crate) async fn add(sdk: &Sdk, input: &Value) -> Result<Value> {
    let (channel, role) = adding(sdk, input).await?;
    let principal = input::principal(input, "principal")?;
    let role: RoleName = role.parse().map_err(|_| Error::Failed)?;
    let grant = sdk
        .grants()
        .grant(channel.id, principal, &role, None, None)
        .await?;
    if kind(&channel) == "private" {
        notice(sdk, channel.id, "added", Some(principal), None).await?;
    }
    Ok(json!({ "channel": channel.id, "grant": grant.id }))
}

/// `channel.remove`: in a private channel, revokes the grants that gave a person or group a
/// place there; in an announcement channel, their Channel poster grants, leaving a Manager as
/// one. Grants from elsewhere, such as a field, are left alone.
pub(crate) async fn remove(sdk: &Sdk, input: &Value) -> Result<Value> {
    let (channel, role) = adding(sdk, input).await?;
    let principal = input::principal(input, "principal")?;
    let private = kind(&channel) == "private";
    let grants: Vec<_> = sdk
        .grants()
        .list(channel.id)
        .await?
        .into_iter()
        .filter(|g| {
            g.principal == principal && g.field.is_none() && (private || g.role.as_str() == role)
        })
        .collect();
    if grants.is_empty() {
        return Err(Error::NotFound);
    }
    for grant in &grants {
        sdk.grants().revoke(channel.id, grant.id).await?;
    }
    if private {
        // Out of a private channel is out of its members too (decision 0062).
        let held = sdk.annotations().on(channel.id).await?;
        if held
            .iter()
            .any(|a| a.kind.as_str() == MEMBERSHIP && a.holder == Some(principal))
        {
            sdk.annotations()
                .clear(channel.id, &crate::name(MEMBERSHIP)?, "", Some(principal))
                .await?;
        }
        notice(sdk, channel.id, "removed", Some(principal), None).await?;
    }
    Ok(json!({ "channel": channel.id }))
}
