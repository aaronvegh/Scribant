//! Direct conversations (spec 8.2, decision 0052): one to fifty people, in the org's Direct
//! container, each holding Contributor through the `participants` field. One set of people
//! has one conversation.

use std::collections::BTreeSet;

use scribant_sdk::{Error, NewObject, Object, ObjectId, PrincipalId, Result, Sdk, Value, json};

use crate::messages::participants;
use crate::names::DIRECT;
use scribant_sdk::input;

/// The most people in a direct conversation (spec 8.2).
const MAX_PARTICIPANTS: usize = 50;

/// How many conversations are read at a time when looking for one.
const PAGE: u32 = 200;

/// The live conversations in `container` with exactly `people`, oldest first. Only those the
/// user takes part in are visible to them, so only those are read.
async fn with(
    sdk: &Sdk,
    container: ObjectId,
    people: &BTreeSet<PrincipalId>,
) -> Result<Vec<Object>> {
    let mut found = Vec::new();
    let mut after = None;
    loop {
        let page = sdk
            .objects()
            .children(container, false, after, PAGE)
            .await?;
        found.extend(
            page.items
                .iter()
                .filter(|o| o.type_ref.name.as_str() == DIRECT && participants(o) == *people)
                .cloned(),
        );
        after = page.items.last().map(|o| o.id);
        if !page.more || after.is_none() {
            break;
        }
    }
    // Ids are `UUIDv7`s, so the oldest sorts first.
    found.sort_by_key(|o| o.id);
    Ok(found)
}

/// `direct.open`: the conversation with exactly `participants` and the user, made if there is
/// none. Every participant must be an active person in the org.
pub(crate) async fn open(sdk: &Sdk, input: &Value) -> Result<Value> {
    let user = sdk.context().user;
    let mut people: BTreeSet<PrincipalId> = input::principals(input, "participants")?
        .into_iter()
        .collect();
    people.insert(user);
    if people.len() > MAX_PARTICIPANTS {
        return Err(Error::Refused(format!(
            "a direct conversation has at most {MAX_PARTICIPANTS} people"
        )));
    }
    let active: BTreeSet<PrincipalId> = sdk
        .directory()
        .people()
        .await?
        .into_iter()
        .filter(|p| p.active)
        .map(|p| p.id)
        .collect();
    if !people.is_subset(&active) {
        return Err(Error::Refused(
            "everyone in a direct conversation is an active person in the org".into(),
        ));
    }
    let container = sdk.objects().direct_container().await?;
    if let Some(existing) = with(sdk, container.id, &people).await?.into_iter().next() {
        return Ok(json!({ "conversation": existing }));
    }
    let mut new = NewObject::new(
        crate::name(DIRECT)?,
        container.id,
        json!({ "participants": people }),
    );
    new.id = input::optional_id(input, "id")?;
    let made = sdk.objects().create(new).await?;
    // Two people may have made the same conversation at once. Both settle on the oldest, and
    // the one who made a newer one puts it in the trash; nothing was posted in it yet.
    let all = with(sdk, container.id, &people).await?;
    match all.first() {
        Some(oldest) if oldest.id != made.id => {
            sdk.objects().trash(made.id, made.version).await?;
            Ok(json!({ "conversation": oldest }))
        }
        _ => Ok(json!({ "conversation": made })),
    }
}
