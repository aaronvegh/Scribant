//! The apps the server runs (spec 7.8, decision 0053): the built-in apps, registered with the
//! plugin host at start, over the server's store, master key and presence.

use std::sync::Arc;

use scribant_chat::Chat;
use scribant_docs_app::Docs;
use scribant_events::Hub;
use scribant_issues::Issues;
use scribant_mail::Mail;
use scribant_model::{ObjectId, PrincipalId};
use scribant_plugin_host::{HostError, PluginHost, Presence, PresenceError, Sealer};
use scribant_sdk::BoxFuture;
use scribant_store::{PermissionContext, Store};

/// Presence for the apps, for `@here`: the hub's, which answers only with people who can view
/// the container (decision 0032).
struct HubPresence(Arc<Hub>);

impl Presence for HubPresence {
    fn online_in(
        &self,
        ctx: PermissionContext,
        container: ObjectId,
    ) -> BoxFuture<'_, Result<Vec<PrincipalId>, PresenceError>> {
        Box::pin(async move {
            self.0
                .presence()
                .online_in(ctx, container)
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "presence could not answer an app");
                    PresenceError
                })
        })
    }
}

/// The plugin host, with every built-in app registered.
///
/// # Errors
/// If a built-in app's manifest is refused, which is a bug the tests catch.
pub(crate) fn host(
    store: Store,
    sealer: Arc<dyn Sealer>,
    hub: Arc<Hub>,
) -> Result<PluginHost, HostError> {
    let mut host = PluginHost::new(store, sealer, Arc::new(HubPresence(hub)));
    host.register_builtin(Arc::new(Chat))?;
    host.register_builtin(Arc::new(Mail))?;
    host.register_builtin(Arc::new(Issues))?;
    host.register_builtin(Arc::new(Docs))?;
    Ok(host)
}

#[cfg(test)]
mod tests {
    use scribant_sdk::App as _;

    #[test]
    fn chat_is_the_chat_app() {
        let manifest = scribant_model::PluginManifest::parse(scribant_chat::Chat.manifest())
            .expect("a valid manifest");
        assert_eq!(manifest.id.as_str(), scribant_model::builtin::CHAT_APP);
    }

    #[test]
    fn issues_is_the_issues_app() {
        let manifest = scribant_model::PluginManifest::parse(scribant_issues::Issues.manifest())
            .expect("a valid manifest");
        assert_eq!(manifest.id.as_str(), scribant_model::builtin::ISSUES_APP);
    }

    #[test]
    fn docs_is_the_docs_app() {
        let manifest = scribant_model::PluginManifest::parse(scribant_docs_app::Docs.manifest())
            .expect("a valid manifest");
        assert_eq!(manifest.id.as_str(), scribant_model::builtin::DOCS_APP);
    }

    #[test]
    fn mail_is_the_mail_app() {
        let manifest = scribant_model::PluginManifest::parse(scribant_mail::Mail.manifest())
            .expect("a valid manifest");
        assert_eq!(manifest.id.as_str(), scribant_model::builtin::MAIL_APP);
    }
}
