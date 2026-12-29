//! The host side of the Scribant SDK (spec 6.1, 7.3, 7.8, decision 0029).
//!
//! The server registers its apps here: the built-in apps, compiled in, and in tests the test
//! app. For each call an app handles, the host makes an [`Sdk`] bound to the acting user, the
//! org and the app. Every SDK call then goes to `scribant-store` with the user's permission
//! context, after the host checks the app's scopes, so an app reaches nothing its user could
//! not and nothing its manifest did not declare (spec 7.4).
//!
//! The WebAssembly runtime joins this crate in Phase 2, behind the same [`Host`] surface.

mod errors;
mod kept;
mod session;

use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use futures::FutureExt as _;
use scribant_model::{
    DeclError, MutationId, Namespace, ObjectId, OrgId, PluginManifest, PrincipalId,
};
use scribant_sdk::{Action, App, BoxFuture, Context, Due, Error as SdkError, Outcome, Sdk};
use scribant_store::{ActionClaim, DueAnnotation, PermissionContext, Store, StoreError};
use tracing::Instrument as _;

use crate::session::Session;

pub use scribant_sdk::Host;

/// Seals and opens secret settings with the instance master key (spec 6.5, 7.3). The server
/// implements it; the host never holds the key.
pub trait Sealer: Send + Sync {
    /// Seals `plain` for `org`, bound to `purpose`: it opens only with the same two.
    ///
    /// # Errors
    /// If sealing fails.
    fn seal(&self, org: OrgId, purpose: &[u8], plain: &[u8]) -> Result<Vec<u8>, SealError>;

    /// Opens what [`Sealer::seal`] sealed for `org` and `purpose`.
    ///
    /// # Errors
    /// If it does not open: the wrong org or purpose, or damaged.
    fn open(&self, org: OrgId, purpose: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError>;
}

/// Who is online, for `@here` (spec 8.1, decision 0032). The server implements it over its
/// presence; the host only asks.
pub trait Presence: Send + Sync {
    /// The people online now who can view `container`, as `ctx`'s user may learn it.
    ///
    /// # Errors
    /// If presence cannot answer.
    fn online_in(
        &self,
        ctx: PermissionContext,
        container: ObjectId,
    ) -> BoxFuture<'_, Result<Vec<PrincipalId>, PresenceError>>;
}

/// Presence could not answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("presence could not answer")]
pub struct PresenceError;

/// Sealing or opening failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a secret could not be sealed or opened")]
pub struct SealError;

/// Why an app could not be registered or installed.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    /// Its manifest is not valid.
    #[error("the app's manifest: {0}")]
    Manifest(#[from] DeclError),
    /// An app with this id is already registered.
    #[error("an app `{0}` is already registered")]
    Duplicate(Namespace),
    /// Only built-in apps use the reserved `scribant` namespace, and built-in apps use only it.
    #[error("`{0}`: the `scribant` namespace is for built-in apps alone")]
    Reserved(Namespace),
    /// A built-in app's types live with the platform's (`scribant_model::builtin`), not in its
    /// manifest.
    #[error("built-in app `{0}` declares types, roles or kinds in its manifest")]
    BuiltinDeclares(Namespace),
    /// No app with this id is registered.
    #[error("no app `{0}`")]
    UnknownApp(Namespace),
    /// Some of the app's declarations are registered in the org, but not exactly these.
    /// Upgrading a plugin comes with plugin installs in Phase 2 (spec 7.6).
    #[error("`{0}` is installed in this org with other declarations")]
    Changed(Namespace),
    /// The store refused.
    #[error(transparent)]
    Store(#[from] StoreError),
}

struct Registered {
    app: Arc<dyn App>,
    manifest: Arc<PluginManifest>,
}

/// The apps a server runs, and the store, sealer and presence they run against.
pub struct PluginHost {
    store: Store,
    sealer: Arc<dyn Sealer>,
    presence: Arc<dyn Presence>,
    apps: BTreeMap<Namespace, Registered>,
}

impl std::fmt::Debug for PluginHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginHost")
            .field("apps", &self.apps.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

fn in_reserved(id: &Namespace) -> bool {
    id.is_builtin() || id.as_str().starts_with("coldline.")
}

impl PluginHost {
    /// A host with no apps yet.
    #[must_use]
    pub fn new(store: Store, sealer: Arc<dyn Sealer>, presence: Arc<dyn Presence>) -> Self {
        Self {
            store,
            sealer,
            presence,
            apps: BTreeMap::new(),
        }
    }

    fn add(&mut self, app: Arc<dyn App>, builtin: bool) -> Result<Namespace, HostError> {
        let manifest = PluginManifest::parse(app.manifest())?;
        let id = manifest.id.clone();
        if in_reserved(&id) != builtin {
            return Err(HostError::Reserved(id));
        }
        let declares = &manifest.declarations;
        if builtin
            && !(declares.types.is_empty()
                && declares.roles.is_empty()
                && declares.annotations.is_empty())
        {
            return Err(HostError::BuiltinDeclares(id));
        }
        if self.apps.contains_key(&id) {
            return Err(HostError::Duplicate(id));
        }
        self.apps.insert(
            id.clone(),
            Registered {
                app,
                manifest: Arc::new(manifest),
            },
        );
        Ok(id)
    }

    /// Registers a built-in app (spec 7.8): its id is in the `scribant` namespace, and its
    /// types are the platform's. Returns its id.
    ///
    /// # Errors
    /// If its manifest is not valid, it declares types, its id is outside `scribant`, or the
    /// id is taken.
    pub fn register_builtin(&mut self, app: Arc<dyn App>) -> Result<Namespace, HostError> {
        self.add(app, true)
    }

    /// Registers an app that is not built in, such as the SDK's test app. Plugins are
    /// installed from packages in Phase 2 (spec 7.6). Returns its id.
    ///
    /// # Errors
    /// If its manifest is not valid, its id is in the `scribant` namespace, or the id is taken.
    pub fn register(&mut self, app: Arc<dyn App>) -> Result<Namespace, HostError> {
        self.add(app, false)
    }

    fn registered(&self, app: &Namespace) -> Result<&Registered, HostError> {
        self.apps
            .get(app)
            .ok_or_else(|| HostError::UnknownApp(app.clone()))
    }

    /// Registers an app's types, roles and kinds in the actor's org, which needs an Owner or
    /// Admin (spec 4.11). Installing again with the same declarations changes nothing.
    ///
    /// # Errors
    /// [`HostError::Changed`] if the org has some of its declarations but not these; or if the
    /// store refuses.
    pub async fn install(&self, ctx: &PermissionContext, app: &Namespace) -> Result<(), HostError> {
        let manifest = &self.registered(app)?.manifest;
        let declares = &manifest.declarations;
        let registry = self.store.registry(ctx).await?;
        // A type or kind counts as present only if what is registered is exactly what the
        // manifest declares; roles are written again each time, unchanged.
        let types_present = declares.types.iter().map(|t| {
            registry
                .latest(&t.type_ref.name)
                .is_some_and(|have| have.to_json() == t.to_json())
        });
        let kinds_present = declares.annotations.iter().map(|k| {
            registry
                .kind(&k.name)
                .is_some_and(|have| have.to_json() == k.to_json())
        });
        let present: Vec<bool> = types_present.chain(kinds_present).collect();
        if present.iter().all(|p| *p) && !present.is_empty() {
            return Ok(());
        }
        if present.iter().any(|p| *p) {
            return Err(HostError::Changed(app.clone()));
        }
        self.store
            .register_types(ctx, &manifest.id, &manifest.declarations_text)
            .await?;
        Ok(())
    }

    /// The SDK for `app`, acting for `ctx`'s user. The server makes one per call. The store
    /// is told which app is acting, so the app writes its own types (decision 0052).
    ///
    /// # Errors
    /// [`SdkError::NotFound`] if no such app is registered; or if the user is not an active
    /// member of the org.
    pub async fn sdk(&self, ctx: &PermissionContext, app: &Namespace) -> Result<Sdk, SdkError> {
        let registered = self.registered(app).map_err(|_| SdkError::NotFound)?;
        let org_roles = self
            .store
            .my_org_roles(ctx)
            .await
            .map_err(errors::from_store)?;
        let context = Context {
            org: ctx.org(),
            app: app.clone(),
            user: ctx.actor(),
            org_roles: org_roles.iter().map(|r| r.as_str().to_owned()).collect(),
            request: uuid::Uuid::now_v7(),
            now: self.store.now(),
        };
        Ok(Sdk::new(Arc::new(Session::new(
            self.store.clone(),
            Arc::clone(&self.sealer),
            Arc::clone(&self.presence),
            PermissionContext::for_app(ctx.org(), ctx.actor(), app.clone()),
            context,
            Arc::clone(&registered.manifest),
        ))))
    }

    /// Runs `app`'s handler for an action taken by `ctx`'s user. A panic in the app is caught,
    /// logged, and reported as a failure (spec 7.4).
    ///
    /// # Errors
    /// Whatever the app reports, or [`SdkError::Failed`] if it panicked.
    pub async fn act(
        &self,
        ctx: &PermissionContext,
        app: &Namespace,
        action: &Action,
    ) -> Result<Outcome, SdkError> {
        let sdk = self.sdk(ctx, app).await?;
        let registered = self.registered(app).map_err(|_| SdkError::NotFound)?;
        let request = sdk.context().request;
        let span = tracing::info_span!(
            "app_action",
            app = %app,
            action = %action.name,
            user = %ctx.actor(),
            org = %ctx.org(),
            %request,
        );
        let _enter = span.enter();
        let handled = AssertUnwindSafe(registered.app.on_action(&sdk, action))
            .catch_unwind()
            .await;
        match handled {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(error)) => {
                tracing::info!(%error, "the app refused the action");
                Err(error)
            }
            Err(_) => {
                tracing::error!("the app panicked handling an action");
                Err(SdkError::Failed)
            }
        }
    }

    /// Calls the app that owns `due`'s kind, acting for its holder, as it falls due (decision
    /// 0056). A holder who is no longer an active member is not acted for: nothing is done.
    /// A panic in the app is caught, logged, and reported as a failure.
    ///
    /// # Errors
    /// [`SdkError::Failed`] or a failure of the server, which the job tries again later;
    /// anything else the app reports, which ends it.
    pub async fn due(&self, org: OrgId, due: DueAnnotation) -> Result<(), SdkError> {
        let ctx = PermissionContext::new(org, due.holder);
        let sdk = match self.sdk(&ctx, &due.app).await {
            Ok(sdk) => sdk,
            // Only the directory is read in making it, so a denial means they are not a member.
            Err(SdkError::Denied { .. }) => {
                tracing::info!(holder = %due.holder, "an annotation fell due for someone no longer a member");
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let registered = self.registered(&due.app).map_err(|_| SdkError::NotFound)?;
        let span = tracing::info_span!(
            "app_due",
            app = %due.app,
            kind = %due.annotation.kind,
            annotation = %due.annotation.id,
            user = %due.holder,
            %org,
            request = %sdk.context().request,
        );
        let call = Due {
            annotation: due.annotation,
        };
        let handled = AssertUnwindSafe(registered.app.on_due(&sdk, &call))
            .catch_unwind()
            .instrument(span.clone())
            .await;
        let _enter = span.enter();
        match handled {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => {
                tracing::info!(%error, "the app could not act on an annotation that fell due");
                Err(error)
            }
            Err(_) => {
                tracing::error!("the app panicked handling an annotation that fell due");
                Err(SdkError::Failed)
            }
        }
    }

    /// [`PluginHost::act`], at most once for each `id` the client chose (decision 0053). An
    /// action sent again gets the result it had, without running again; one still running for
    /// an earlier send is refused, to be sent again later. A failure of the server is not
    /// kept, so it may be tried again.
    ///
    /// # Errors
    /// As [`PluginHost::act`]; [`SdkError::Refused`] if the id is another person's, or the
    /// action is running.
    pub async fn act_once(
        &self,
        ctx: &PermissionContext,
        id: MutationId,
        app: &Namespace,
        action: &Action,
    ) -> Result<Outcome, SdkError> {
        match self
            .store
            .claim_action(ctx, id)
            .await
            .map_err(errors::from_store)?
        {
            ActionClaim::Done(kept) => return kept::read(&kept),
            ActionClaim::Running => {
                return Err(SdkError::Refused(
                    "this action is still running; send it again later".into(),
                ));
            }
            ActionClaim::Claimed => {}
        }
        let result = self.act(ctx, app, action).await;
        let keep = match &result {
            Err(SdkError::Failed) => None,
            other => Some(kept::write(other)),
        };
        self.store
            .finish_action(ctx, id, keep.as_ref())
            .await
            .map_err(errors::from_store)?;
        result
    }
}
