//! The client core for a native app (decision 0174).
//!
//! The app and the core talk in lines of JSON. The app sends a request, with an `id` of its
//! choosing; the core answers with the same `id`, and sends a line of its own whenever
//! something the app shows has changed:
//!
//! ```text
//! → {"id": 1, "op": "watch", "account": "…", "query": {"kind": "conversations"}}
//! ← {"id": 1, "ok": {"id": "w1", "result": {…}}}
//! ← {"event": "change", "change": {"kind": "live", "watch": "w1", "result": {…}}}
//! ```
//!
//! A request that fails is answered with `{"id": 1, "error": {"kind": "…", "message": "…"}}`:
//! the kind is for the app to choose what to say, in the person's language, and the message
//! is a detail it may show inside that.
//!
//! [`Bridge`] is all of that in safe Rust. [`ffi`] is the three C functions through which
//! Swift starts it, sends to it and stops it, in the app's own process: iOS allows an app no
//! helper process, so the core cannot run beside the app as the CLI's does. Those functions
//! are the only `unsafe` in Scribant's own code, and the only place it is allowed.

mod admin;
mod chat;
mod docs;
mod document;
pub mod ffi;
mod files;
mod issues;
mod mail;
mod mail_setup;
mod notifications;
mod objects;
mod protocol;
mod search;
mod settings;
mod updates;
mod words;

use std::path::PathBuf;
use std::sync::Arc;

use scribant_client_core::push::PushAccounts;
use scribant_client_core::secrets::SecretStore;
use scribant_client_core::secrets::file::FileSecrets;
use scribant_client_core::{Client, ClientConfig, KeyVault, SoftwareVault};
use serde::Deserialize;
use serde_json::{Value, json};

/// Why the bridge could not start.
#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    /// What the app passed to start with could not be read.
    #[error("the configuration could not be read: {0}")]
    Config(String),
    /// The keys this configuration asks for are not kept that way on this platform.
    #[error("keys are not kept that way here: {0}")]
    Keys(&'static str),
    /// The client core could not start.
    #[error(transparent)]
    Client(#[from] scribant_client_core::ClientError),
    /// The threads that answer requests could not be made.
    #[error("the bridge's threads could not be made: {0}")]
    Runtime(#[from] std::io::Error),
}

/// What the app passes to start the core with.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// Where accounts are kept: the app's own data folder.
    pub data_dir: PathBuf,
    /// Where keys are kept.
    pub keys: Keys,
}

/// Where device keys and each account's database key are kept.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Keys {
    /// In files beside the accounts, as the `scribant` CLI keeps them. For development, where an
    /// app that is not signed cannot use the keychain.
    Files,
    /// In the keychain and the Secure Enclave, as a signed app keeps them.
    #[serde(rename_all = "camelCase")]
    Apple {
        /// The keychain service the database keys are kept under: the app's identifier. They
        /// are kept in the app's own keychain group, which its extensions cannot read.
        service: String,
        /// The keychain group the app shares with its Notification Service Extension, on iOS:
        /// the device keys are kept there, and each account's sign-in details for the
        /// extension (spec 5.10, decision 0144). None on the Mac, which is not pushed to.
        #[serde(default)]
        access_group: Option<String>,
    },
}

/// Where an account's database key is kept, where its device key is, and where its sign-in
/// details are kept for the Notification Service Extension, if anywhere.
type Stores = (
    Arc<dyn SecretStore>,
    Arc<dyn KeyVault>,
    Option<Arc<dyn PushAccounts>>,
);

impl Keys {
    /// Where the accounts are kept in the data folder. A folder with its keys in files is one
    /// the `scribant` CLI keeps: accounts in `client`, beside `secrets`. An app with its keys in
    /// the keychain has the folder to itself, and its accounts lie in it, where the app has
    /// kept them since its first release: a build that looked anywhere else would find none
    /// and ask the person to join again.
    fn accounts(&self, config: &Config) -> PathBuf {
        match self {
            Self::Files => config.data_dir.join("client"),
            Self::Apple { .. } => config.data_dir.clone(),
        }
    }

    fn stores(&self, config: &Config) -> Result<Stores, BridgeError> {
        match self {
            Self::Files => {
                let secrets: Arc<dyn SecretStore> =
                    Arc::new(FileSecrets::open(config.data_dir.join("secrets"))?);
                let vault: Arc<dyn KeyVault> = Arc::new(SoftwareVault::new(Arc::clone(&secrets)));
                Ok((secrets, vault, None))
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            Self::Apple {
                service,
                access_group,
            } => {
                use scribant_client_core::keys::enclave::EnclaveVault;
                use scribant_client_core::push::KeychainPushAccounts;
                use scribant_client_core::secrets::keychain::KeychainSecrets;
                // The database keys stay in the app's own group, where the earlier iOS app
                // kept them, so that its update finds them (decision 0186).
                let push = access_group.as_ref().map(|group| {
                    Arc::new(KeychainPushAccounts::new(Some(group.clone())))
                        as Arc<dyn PushAccounts>
                });
                Ok((
                    Arc::new(KeychainSecrets::new(service.clone(), None)),
                    Arc::new(EnclaveVault::new(access_group.clone())),
                    push,
                ))
            }
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            Self::Apple { .. } => Err(BridgeError::Keys("the keychain is Apple's")),
        }
    }
}

/// Where the core's lines go: answers and changes, one JSON value each, on any thread.
pub type Out = Arc<dyn Fn(&str) + Send + Sync>;

/// The client core, answering an app's requests and telling it of changes.
pub struct Bridge {
    client: Arc<Client>,
    runtime: Option<tokio::runtime::Runtime>,
    out: Out,
}

impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge").finish_non_exhaustive()
    }
}

impl Bridge {
    /// Starts the core as `config` says, with its lines going to `out`.
    ///
    /// # Errors
    /// If the keys cannot be kept as asked, or the core or its threads cannot start.
    pub fn start(config: &Config, out: Out) -> Result<Self, BridgeError> {
        let (secrets, vault, push) = config.keys.stores(config)?;
        Self::start_with(config.keys.accounts(config), secrets, vault, push, out)
    }

    /// Starts the core in `data_dir` with the stores given, as the tests do.
    ///
    /// # Errors
    /// If the core or its threads cannot start.
    pub fn with_stores(
        data_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
        vault: Arc<dyn KeyVault>,
        out: Out,
    ) -> Result<Self, BridgeError> {
        Self::start_with(data_dir, secrets, vault, None, out)
    }

    fn start_with(
        data_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
        vault: Arc<dyn KeyVault>,
        push_accounts: Option<Arc<dyn PushAccounts>>,
        out: Out,
    ) -> Result<Self, BridgeError> {
        let changes = Arc::clone(&out);
        let client = Client::start(ClientConfig {
            data_dir,
            secrets,
            vault,
            on_change: Arc::new(move |change| match serde_json::to_value(&change) {
                Ok(change) => changes(&json!({ "event": "change", "change": change }).to_string()),
                Err(error) => tracing::warn!(%error, "a change could not be written for the app"),
            }),
            push_accounts,
        })?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("scribant-bridge")
            .enable_all()
            .build()?;
        Ok(Self {
            client: Arc::new(client),
            runtime: Some(runtime),
            out,
        })
    }

    /// The client core itself.
    #[must_use]
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Takes one request, a line of JSON. Its answer goes to `out` when it is ready, which may
    /// be after later requests' answers. A line that is not a request is answered with an
    /// error, under its `id` when it has one.
    pub fn send(&self, line: &str) {
        let Some(runtime) = &self.runtime else { return };
        let out = Arc::clone(&self.out);
        let request = match serde_json::from_str::<Value>(line) {
            Ok(request) => request,
            Err(error) => {
                let error = protocol::Failure::not_allowed(format!("not JSON: {error}"));
                out(&json!({ "id": null, "error": error }).to_string());
                return;
            }
        };
        let client = Arc::clone(&self.client);
        runtime.spawn(async move {
            let id = request.get("id").cloned().unwrap_or(Value::Null);
            let line = match protocol::answer(&client, request, &out).await {
                Ok(ok) => json!({ "id": id, "ok": ok }),
                Err(error) => json!({ "id": id, "error": error }),
            };
            out(&line.to_string());
        });
    }

    /// Stops the core, waiting a few seconds at most for each account to close its store.
    pub fn stop(mut self) {
        self.close();
    }

    fn close(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // Not waited for: a request still running has nobody left to answer.
            runtime.shutdown_background();
            self.client.shutdown();
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.close();
    }
}
