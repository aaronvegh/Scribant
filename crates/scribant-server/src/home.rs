//! The org's home (spec 8.2, decision 0061): an open space named for the org, holding #home, a
//! channel every member is in.
//!
//! At start, for every org it serves, the server makes whichever of the two is missing, acting
//! as the org's longest-standing active Owner and through Chat, as anyone would. The store keeps
//! their ids before they are made, so a start cut short finishes the same home the next time.
//! It then joins every active member who has not joined. A person who enrols later is joined as
//! they enrol, and in an org made since the server started, the first enrolment makes the home. Chat refuses to let anyone leave or archive #home, and the store to trash, move or
//! close the space or the channel.

use scribant_model::{OrgId, PrincipalId, builtin};
use scribant_plugin_host::PluginHost;
use scribant_sdk::{Action, Error as AppError};
use scribant_store::{NewObject, PermissionContext, Store, StoreError};
use serde_json::json;

/// The channel's name.
pub(crate) const HOME: &str = "home";

/// Why an org's home could not be made, or someone joined to it.
#[derive(Debug, thiserror::Error)]
pub(crate) enum HomeError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("Chat: {0}")]
    Chat(#[from] AppError),
}

/// The Chat app's id. It is a constant, which the tests check is a namespace.
fn chat() -> Result<scribant_model::Namespace, HomeError> {
    builtin::CHAT_APP
        .parse()
        .map_err(|_| HomeError::Chat(AppError::Failed))
}

/// Makes every served org's home, and joins its members. A failure in one org is logged and
/// leaves the others; the next start tries again.
pub(crate) async fn settle_all(store: &Store, apps: &PluginHost) {
    let orgs = match store.served_orgs().await {
        Ok(orgs) => orgs,
        Err(error) => {
            tracing::error!(%error, "the orgs could not be listed to make their homes");
            return;
        }
    };
    for org in orgs {
        if let Err(error) = settle(store, apps, org).await {
            tracing::error!(%org, %error, "the org's home could not be made");
        }
    }
}

/// Makes `org`'s home if it is missing, and joins every active member to #home.
///
/// # Errors
/// If the store or Chat refuses or fails.
#[tracing::instrument(skip(store, apps))]
pub(crate) async fn settle(store: &Store, apps: &PluginHost, org: OrgId) -> Result<(), HomeError> {
    let Some(owner) = store.an_active_owner(org).await? else {
        tracing::warn!("the org has no active Owner to make its home as");
        return Ok(());
    };
    let ctx = PermissionContext::new(org, owner);
    let state = store.reserve_home(&ctx).await?;
    let home = state.home;
    if !state.space_made {
        let directory = store.directory(&ctx).await?;
        let root = store.root(&ctx).await?;
        let mut new = NewObject::new(
            builtin::space(),
            root.id,
            json!({ "name": directory.org_name }),
        );
        // Open, so that All Members holds Contributor on it.
        new.id = Some(home.space);
        store.create(&ctx, new).await?;
        tracing::info!(space = %home.space, "made the org's home space");
    }
    if !state.channel_made {
        let action = Action {
            name: "channel.create".into(),
            target: None,
            input: json!({
                "id": home.channel,
                "space": home.space,
                "name": HOME,
                "kind": "open",
            }),
        };
        apps.act(&ctx, &chat()?, &action).await?;
        tracing::info!(channel = %home.channel, "made #home");
    }
    let joined: Vec<PrincipalId> = store
        .annotations(&ctx, home.channel)
        .await?
        .into_iter()
        .filter(|a| a.kind == builtin::chat_membership())
        .filter_map(|a| a.holder)
        .collect();
    let people = store.directory(&ctx).await?.people;
    for person in people
        .iter()
        .filter(|p| p.active && !joined.contains(&p.id))
    {
        join(apps, org, person.id, home.channel).await?;
    }
    Ok(())
}

/// Joins someone who has just enrolled to #home. An org made while the server runs, as
/// `scribant setup` makes one, has no home yet: it is made now, which joins everyone.
///
/// # Errors
/// If the store or Chat refuses or fails.
#[tracing::instrument(skip(store, apps))]
pub(crate) async fn welcome(
    store: &Store,
    apps: &PluginHost,
    org: OrgId,
    user: PrincipalId,
) -> Result<(), HomeError> {
    let ctx = PermissionContext::new(org, user);
    match store.directory(&ctx).await?.home {
        Some(home) => join(apps, org, user, home.channel).await,
        None => settle(store, apps, org).await,
    }
}

/// `user` joins #home, through Chat, as if they had asked. Joining twice changes nothing.
async fn join(
    apps: &PluginHost,
    org: OrgId,
    user: PrincipalId,
    channel: scribant_model::ObjectId,
) -> Result<(), HomeError> {
    let action = Action {
        name: "channel.join".into(),
        target: Some(channel),
        input: json!({ "channel": channel }),
    };
    apps.act(&PermissionContext::new(org, user), &chat()?, &action)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat_is_a_namespace() {
        assert_eq!(
            super::chat().expect("a namespace").as_str(),
            scribant_model::builtin::CHAT_APP
        );
    }
}
