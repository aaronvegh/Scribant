//! Messages: posting, replies, editing, deleting, reactions, pins, system notices, and who a
//! new message notifies (spec 8.1, 8.2, decision 0053).

use std::collections::BTreeSet;

use scribant_sdk::rich_text::{self, Mentioned};
use scribant_sdk::{
    Audience, Error, Map, NewMessage, Object, ObjectId, PrincipalId, Reason, Result, Sdk, Value,
    json,
};

use crate::names::{CHANNEL, DIRECT, MEMBERSHIP, MENTION_ALL, MESSAGE, PIN, REACTION};
use scribant_sdk::input;

/// The most people or groups one audience may name (decision 0053).
const AUDIENCE_LIMIT: usize = 1000;

/// How many children are read at a time when walking a thread.
const PAGE: u32 = 200;

/// The longest reaction, in characters: an emoji, or a short name such as `:tada:`.
const MAX_EMOJI_CHARS: usize = 64;

fn is(object: &Object, type_name: &str) -> bool {
    object.type_ref.name.as_str() == type_name
}

/// Where a message, or a reply, is posted.
pub(crate) struct Place {
    /// The channel or direct conversation.
    pub(crate) conversation: Object,
    /// For a reply, the message it answers.
    pub(crate) thread: Option<Object>,
}

impl Place {
    fn is_direct(&self) -> bool {
        is(&self.conversation, DIRECT)
    }
}

/// The conversation `object` is, or is in: a channel or a direct conversation, and, for a
/// message in a thread, the message that starts it.
async fn place_of(sdk: &Sdk, object: Object) -> Result<Place> {
    if is(&object, CHANNEL) || is(&object, DIRECT) {
        return Ok(Place {
            conversation: object,
            thread: None,
        });
    }
    if !is(&object, MESSAGE) {
        return Err(Error::Refused("this is not a conversation".into()));
    }
    let parent = sdk
        .objects()
        .get(object.parent.ok_or(Error::NotFound)?)
        .await?;
    if is(&parent, MESSAGE) {
        // A reply: its thread is its parent, and the conversation is above that.
        let conversation = sdk
            .objects()
            .get(parent.parent.ok_or(Error::NotFound)?)
            .await?;
        return Ok(Place {
            conversation,
            thread: Some(parent),
        });
    }
    Ok(Place {
        conversation: parent,
        thread: None,
    })
}

/// Refuses a change in an archived channel, which is read-only (spec 8.2).
pub(crate) fn writable(conversation: &Object) -> Result<()> {
    if conversation.lifecycle_state.as_deref() == Some("archived") {
        return Err(Error::Refused("this channel is archived".into()));
    }
    Ok(())
}

/// Posts a system notice in a conversation (spec 8.2). It notifies nobody.
pub(crate) async fn notice(
    sdk: &Sdk,
    conversation: ObjectId,
    notice: &str,
    subject: Option<PrincipalId>,
    text: Option<&str>,
) -> Result<Object> {
    let mut body = Map::new();
    body.insert("notice".into(), json!(notice));
    if let Some(subject) = subject {
        body.insert("notice_subject".into(), json!(subject));
    }
    if let Some(text) = text {
        body.insert("notice_text".into(), json!(truncated(text, 250)));
    }
    sdk.messaging()
        .post(NewMessage {
            id: ObjectId::generate(),
            type_name: crate::name(MESSAGE)?,
            parent: conversation,
            body: Value::Object(body),
            audiences: Vec::new(),
            deliver: false,
        })
        .await
}

fn truncated(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

/// A channel's members: those who joined it, and in a private channel those granted on it
/// directly (decision 0053). A direct conversation's are its participants.
pub(crate) async fn members(sdk: &Sdk, conversation: &Object) -> Result<BTreeSet<PrincipalId>> {
    if is(conversation, DIRECT) {
        return Ok(participants(conversation));
    }
    let mut members: BTreeSet<PrincipalId> = sdk
        .annotations()
        .on(conversation.id)
        .await?
        .into_iter()
        .filter(|a| a.kind.as_str() == MEMBERSHIP)
        .filter_map(|a| a.holder)
        .collect();
    if conversation.body.get("kind").and_then(Value::as_str) == Some("private") {
        members.extend(
            sdk.grants()
                .list(conversation.id)
                .await?
                .into_iter()
                .filter(|g| g.field.is_none())
                .map(|g| g.principal),
        );
    }
    Ok(members)
}

/// A direct conversation's participants.
pub(crate) fn participants(conversation: &Object) -> BTreeSet<PrincipalId> {
    conversation
        .body
        .get("participants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str()?.parse().ok())
        .collect()
}

/// Everyone who took part in a thread: who started it, and everyone who replied.
async fn thread_people(sdk: &Sdk, thread: &Object) -> Result<BTreeSet<PrincipalId>> {
    let mut people = BTreeSet::from([thread.created_by]);
    let mut after = None;
    loop {
        let page = sdk
            .objects()
            .children(thread.id, false, after, PAGE)
            .await?;
        people.extend(
            page.items
                .iter()
                .filter(|o| o.body.get("notice").is_none())
                .map(|o| o.created_by),
        );
        after = page.items.last().map(|o| o.id);
        if !page.more || after.is_none() {
            return Ok(people);
        }
    }
}

/// Audiences for `reason`, each within the limit.
fn audiences(reason: Reason, people: impl IntoIterator<Item = PrincipalId>) -> Vec<Audience> {
    let people: Vec<PrincipalId> = people.into_iter().collect();
    people
        .chunks(AUDIENCE_LIMIT)
        .map(|chunk| Audience {
            reason,
            principals: chunk.to_vec(),
        })
        .collect()
}

/// Whether the body uses `@here` and `@channel`, refusing either where the user may not use
/// it (spec 8.1, decision 0052).
async fn mentions_all(sdk: &Sdk, place: &Place, body: &Value) -> Result<(bool, bool)> {
    let (_, summary, _) = rich_text::validate(body)
        .map_err(|errors| Error::Invalid(errors.iter().map(ToString::to_string).collect()))?;
    let here = summary.mentions.contains(&Mentioned::Here);
    let channel = summary.mentions.contains(&Mentioned::Channel);
    if (here || channel) && !place.is_direct() {
        let allowed = place.conversation.body.get("mention_all") == Some(&json!(true))
            || sdk
                .objects()
                .verbs(place.conversation.id)
                .await?
                .contains(MENTION_ALL);
        if !allowed {
            return Err(Error::Denied {
                action: MENTION_ALL.into(),
            });
        }
    }
    Ok((here, channel))
}

/// `message.post`: posts a message in a conversation, or a reply when `conversation` is a
/// message at the top of one. Notifies as decision 0053 says, each person once.
pub(crate) async fn post(sdk: &Sdk, input: &Value) -> Result<Value> {
    let id = input::id(input, "id")?;
    let body = input::value(input, "body")?;
    let also_in_channel = input::optional_bool(input, "also_in_channel")?.unwrap_or(false);
    // `place.thread` is the message replied to, if any.
    let place = thread_place(sdk, input::id(input, "conversation")?).await?;
    if also_in_channel && place.thread.is_none() {
        return Err(Error::Refused(
            "only a reply is also posted to the conversation".into(),
        ));
    }
    writable(&place.conversation)?;
    let (here, channel) = mentions_all(sdk, &place, body).await?;

    let mut told = Vec::new();
    if channel {
        told.extend(audiences(
            Reason::Mention,
            members(sdk, &place.conversation).await?,
        ));
    }
    if here {
        let online = sdk.messaging().online(place.conversation.id).await?;
        told.extend(audiences(Reason::Mention, online));
    }
    if let Some(thread) = &place.thread {
        told.extend(audiences(Reason::Reply, thread_people(sdk, thread).await?));
    }
    if place.thread.is_none() || also_in_channel {
        let reason = if place.is_direct() {
            Reason::Message
        } else {
            Reason::Activity
        };
        told.extend(audiences(reason, members(sdk, &place.conversation).await?));
    }

    let mut message_body = Map::new();
    message_body.insert("body".into(), body.clone());
    // Its files: attached in the post's transaction, so its readers can open each one, or
    // nothing is posted (decision 0076).
    if let Some(files) = input::optional_ids(input, "attachments")?
        && !files.is_empty()
    {
        message_body.insert("attachments".into(), json!(files));
    }
    if also_in_channel {
        message_body.insert("also_in_channel".into(), json!(true));
    }
    let parent = place
        .thread
        .as_ref()
        .map_or(place.conversation.id, |t| t.id);
    let message = sdk
        .messaging()
        .post(NewMessage {
            id,
            type_name: crate::name(MESSAGE)?,
            parent,
            body: Value::Object(message_body),
            audiences: told,
            deliver: false,
        })
        .await?;
    Ok(json!({ "message": message }))
}

/// Where a message is posted to `on`: a conversation, or, when `on` is a message at the top of
/// one, its thread, whose `thread` is that message. Threads are one level deep.
pub(crate) async fn thread_place(sdk: &Sdk, on: ObjectId) -> Result<Place> {
    let target = sdk.objects().get(on).await?;
    let replying = is(&target, MESSAGE);
    let place = place_of(sdk, target.clone()).await?;
    if replying && place.thread.is_some() {
        return Err(Error::Refused(
            "threads are one level deep: reply to the message that starts it".into(),
        ));
    }
    Ok(Place {
        conversation: place.conversation,
        thread: replying.then_some(target),
    })
}

/// Checks now that the user may post `body` at `place`, as posting it will: the channel is
/// not archived, any `@channel` or `@here` is theirs to use, and they may post there, or
/// reply in the thread (decision 0052).
pub(crate) async fn may_post(sdk: &Sdk, place: &Place, body: &Value) -> Result<()> {
    writable(&place.conversation)?;
    mentions_all(sdk, place, body).await?;
    let (object, verb) = match &place.thread {
        Some(thread) => (thread.id, "comment"),
        None => (place.conversation.id, "create_child"),
    };
    if sdk.objects().verbs(object).await?.contains(verb) {
        Ok(())
    } else {
        Err(Error::Denied {
            action: verb.into(),
        })
    }
}

/// A message to change, with its conversation, refusing a notice or one in an archived
/// channel.
async fn changeable(sdk: &Sdk, input: &Value) -> Result<(Object, Place)> {
    let message = sdk.objects().get(input::id(input, "message")?).await?;
    if !is(&message, MESSAGE) {
        return Err(Error::Refused("this is not a message".into()));
    }
    let place = place_of(sdk, message.clone()).await?;
    writable(&place.conversation)?;
    Ok((message, place))
}

/// `message.edit`: the author changes their message's body. The store keeps the earlier
/// version (spec 8.8) and notifies people newly mentioned.
pub(crate) async fn edit(sdk: &Sdk, input: &Value) -> Result<Value> {
    let (message, place) = changeable(sdk, input).await?;
    if message.body.get("notice").is_some() {
        return Err(Error::Refused("a system notice is not edited".into()));
    }
    if message.created_by != sdk.context().user {
        return Err(Error::Denied {
            action: "edit".into(),
        });
    }
    let body = input::value(input, "body")?;
    mentions_all(sdk, &place, body).await?;
    let mut patch = Map::new();
    patch.insert("body".into(), body.clone());
    // Files left out are no longer attached; ones added are attached (decision 0076).
    if let Some(files) = input::optional_ids(input, "attachments")? {
        let files = if files.is_empty() {
            Value::Null
        } else {
            json!(files)
        };
        patch.insert("attachments".into(), files);
    }
    let edited = sdk
        .objects()
        .update(message.id, input::base(input)?, patch)
        .await?;
    Ok(json!({ "message": edited }))
}

/// `message.delete`: moves a message, and its replies, to the trash. For its author, or for
/// someone with `manage` on it, who moderates.
pub(crate) async fn delete(sdk: &Sdk, input: &Value) -> Result<Value> {
    let (message, _) = changeable(sdk, input).await?;
    let user = sdk.context().user;
    if message.created_by != user && !sdk.objects().verbs(message.id).await?.contains("manage") {
        return Err(Error::Denied {
            action: "manage".into(),
        });
    }
    let trashed = sdk.objects().trash(message.id, input::base(input)?).await?;
    Ok(json!({ "message": trashed }))
}

/// `message.react` and `message.unreact`: the user's reaction with one emoji.
pub(crate) async fn react(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let (message, _) = changeable(sdk, input).await?;
    let emoji = input::text(input, "emoji")?;
    let chars = emoji.chars().count();
    if chars == 0
        || chars > MAX_EMOJI_CHARS
        || emoji.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(Error::Refused("`emoji` is not a reaction".into()));
    }
    let kind = crate::name(REACTION)?;
    if on {
        sdk.annotations()
            .set(message.id, &kind, emoji, json!({}))
            .await?;
    } else {
        sdk.annotations()
            .clear(message.id, &kind, emoji, None)
            .await?;
    }
    Ok(json!({ "message": message.id }))
}

/// `message.pin` and `message.unpin`: pins a message in its conversation, for everyone who
/// may post there.
pub(crate) async fn pin(sdk: &Sdk, input: &Value, on: bool) -> Result<Value> {
    let (message, _) = changeable(sdk, input).await?;
    let kind = crate::name(PIN)?;
    if on {
        sdk.annotations()
            .set(message.id, &kind, "", json!({}))
            .await?;
    } else {
        sdk.annotations().clear(message.id, &kind, "", None).await?;
    }
    Ok(json!({ "message": message.id }))
}
