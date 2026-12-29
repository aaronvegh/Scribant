//! What an app implements (spec 7.3, plugin exports).
//!
//! A built-in app is compiled into the server (spec 7.8) and registered with it; a plugin's
//! WebAssembly component (Phase 2) exports the same. Phase 1 has the manifest, actions, and
//! annotations falling due (decision 0056). The other exports (`validate`, `on-event`,
//! `on-schedule`, `view-data`, `migrate`) are added as the steps that need them arrive, each
//! with its host side.

use futures::future::BoxFuture;
use scribant_model::{Annotation, ObjectId};
use serde_json::Value;

use crate::Sdk;
use crate::error::Result;

/// Something a user did that an app handles: pressed a button, submitted a form, or, for a
/// built-in app's own UI, asked it to do something.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    /// The action's name, which the app defines.
    pub name: String,
    /// The object it is about, if any.
    pub target: Option<ObjectId>,
    /// What came with it.
    pub input: Value,
}

/// What an action leads to (spec 7.3, `on-action`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// A message to show the user.
    pub message: Option<String>,
    /// An object to open.
    pub open: Option<ObjectId>,
    /// Whether the view should be drawn again.
    pub refresh: bool,
    /// Data for a built-in app's own UI.
    pub data: Option<Value>,
}

impl Outcome {
    /// Nothing more to do.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Show `message`.
    #[must_use]
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
            ..Self::default()
        }
    }

    /// Open `object`.
    #[must_use]
    pub fn open(object: ObjectId) -> Self {
        Self {
            open: Some(object),
            ..Self::default()
        }
    }

    /// The same, drawing the view again too.
    #[must_use]
    pub fn refresh(mut self) -> Self {
        self.refresh = true;
        self
    }

    /// The same, with data for the app's own UI.
    #[must_use]
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

/// An annotation of one of the app's kinds whose due time has come (decision 0056).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    /// The annotation, as it is now: the version that fell due.
    pub annotation: Annotation,
}

/// An app.
pub trait App: Send + Sync + 'static {
    /// The app's manifest (spec 7.2): its identity, scopes and declarations, as TOML.
    fn manifest(&self) -> &'static str;

    /// Handles an action, acting for the user who took it.
    ///
    /// # Errors
    /// Whatever the app reports; the server shows it to the user and logs it for admins.
    fn on_action<'a>(&'a self, sdk: &'a Sdk, action: &'a Action) -> BoxFuture<'a, Result<Outcome>>;

    /// Handles an annotation of one of the app's kinds falling due, acting for its holder
    /// (decision 0056): at the time its kind's `due` field names, once for each version set
    /// with one. An app with no such kinds need not implement it.
    ///
    /// # Errors
    /// [`crate::Error::Failed`], or any failure of the server, to be called again later;
    /// anything else, such as a refusal, ends the call, and the app should have told the
    /// user what it could not do.
    fn on_due<'a>(&'a self, sdk: &'a Sdk, due: &'a Due) -> BoxFuture<'a, Result<()>> {
        let _ = (sdk, due);
        Box::pin(async { Ok(()) })
    }
}
