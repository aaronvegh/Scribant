//! The client: every account on this device, and what the UI asks of them (spec 9.1, 9.4).
//!
//! Each account is one org the user belongs to. It has its own folder under the data
//! directory, named by a random local id that says nothing about the org. In it is the
//! encrypted database; its key and the device key are in the platform keystore, under labels
//! made from the same id. Each account runs its own engine ([`crate::engine`]).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use scribant_model::{EnrolmentCode, ObjectId, PrincipalId, builtin};
use uuid::Uuid;

use crate::appearance::{Appearance, AppearanceView};
use crate::connection::{Connection, Endpoint};
use crate::engine::{AccountHandle, Wipe};
use crate::error::{ClientError, Result};
use crate::keys::KeyVault;
use crate::mutation::Op;
use crate::secrets::{Secret, SecretStore};
use crate::store::{AccountRecord, LocalStore};
use crate::updates::{UpdateSettings, Updates};
use crate::view::{
    AccountView, AnnotationView, Change, DirectoryView, GrantView, ObjectView, OrgPreview,
    OutboxEntryView, UndoneView,
};

/// The folder under the data directory that holds the accounts.
const ACCOUNTS: &str = "accounts";

/// How the client is set up on this device.
pub struct ClientConfig {
    /// Where accounts are kept: the app's own data folder.
    pub data_dir: PathBuf,
    /// The platform keystore, for each account's database key.
    pub secrets: Arc<dyn SecretStore>,
    /// Where device keys are made and kept: the Secure Enclave on Apple platforms.
    pub vault: Arc<dyn KeyVault>,
    /// Called on any thread when something the UI shows has changed.
    pub on_change: Arc<dyn Fn(Change) + Send + Sync>,
    /// Where each account's sign-in details are kept for the phone's Notification Service
    /// Extension (spec 5.10, decision 0144): on iOS, the keychain group it shares. None where
    /// nothing is pushed to.
    pub push_accounts: Option<Arc<dyn crate::push::PushAccounts>>,
}

impl std::fmt::Debug for ClientConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientConfig")
            .field("data_dir", &self.data_dir)
            .finish_non_exhaustive()
    }
}

/// Enrolling this device in an org (spec 5.3).
#[derive(Debug, Clone)]
pub struct EnrolRequest {
    /// The org address, such as `scribant.example.gov`, with `:port` if not 443.
    pub address: String,
    /// The org key's fingerprint, as the user confirmed it.
    pub fingerprint: String,
    /// The enrolment code from the invitation.
    pub code: String,
    /// What to call this device, such as "Ada's laptop".
    pub device_name: String,
    /// Certificates to trust besides the system's, DER-encoded, for a self-hosted server
    /// with its own authority.
    pub extra_roots: Vec<Vec<u8>>,
    /// An address to connect to instead of resolving the org address.
    pub connect_to: Option<SocketAddr>,
}

/// The client: all accounts on this device.
pub struct Client {
    config: ClientConfig,
    accounts: Arc<Mutex<Accounts>>,
    /// How the app looks on this device.
    appearance: Appearance,
    updates: Updates,
    /// One for each account thread started, heard from when it ends.
    threads: Mutex<Vec<std::sync::mpsc::Receiver<()>>>,
}

/// How long dropping the client waits for its accounts' threads to end.
const SHUTDOWN: std::time::Duration = std::time::Duration::from_secs(5);

impl Client {
    /// The app is in front again after a time when it could not run: every account checks its
    /// connection at once, and connects again without waiting if it had none (spec 5.13).
    pub fn resumed(&self) {
        if let Ok(accounts) = self.accounts.lock() {
            for handle in accounts.values() {
                handle.resumed();
            }
        }
    }

    /// Stops every account and waits, a few seconds at most, for its thread to close its store,
    /// so that the process can exit without cutting off a write, or the database's own clean-up,
    /// half-way. The app calls it as it quits; dropping the client calls it too. It blocks.
    pub fn shutdown(&self) {
        if let Ok(accounts) = self.accounts.lock() {
            for handle in accounts.values() {
                handle.stop();
            }
        }
        let threads: Vec<_> = match self.threads.lock() {
            Ok(mut threads) => threads.drain(..).collect(),
            Err(_) => return,
        };
        let deadline = std::time::Instant::now() + SHUTDOWN;
        for ended in threads {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if ended.recv_timeout(left) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                tracing::warn!("an account's thread did not stop in time");
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shutdown();
    }
}

type Accounts = BTreeMap<String, AccountHandle>;

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

fn database_secret(id: &str) -> String {
    format!("coldline.database.{id}")
}

pub(crate) fn key_label(id: &str) -> String {
    format!("coldline.device.{id}")
}

/// Splits `host[:port]`.
fn endpoint(
    address: &str,
    extra_roots: Vec<Vec<u8>>,
    connect_to: Option<SocketAddr>,
) -> Result<Endpoint> {
    let address = address.trim();
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (
            host,
            port.parse::<u16>()
                .map_err(|_| ClientError::NotAllowed(format!("{port:?} is not a port")))?,
        ),
        _ => (address, 443),
    };
    if host.is_empty() || host.contains(['/', ' ']) {
        return Err(ClientError::NotAllowed(format!(
            "{address:?} is not an org address"
        )));
    }
    Ok(Endpoint {
        host: host.to_ascii_lowercase(),
        port,
        connect_to,
        extra_roots,
    })
}

/// Runs `f` on a thread of its own with a `LocalSet`, as Cap'n Proto RPC needs, and returns
/// its result to any runtime.
async fn on_local_thread<T, F>(f: impl FnOnce() -> F + Send + 'static) -> Result<T>
where
    T: Send + 'static,
    F: std::future::Future<Output = Result<T>>,
{
    let (reply, answer) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("scribant-enrol".into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| ClientError::Network(e.to_string()))
                .and_then(|runtime| tokio::task::LocalSet::new().block_on(&runtime, f()));
            let _ = reply.send(result);
        })
        .map_err(|e| ClientError::Network(e.to_string()))?;
    answer
        .await
        .map_err(|_| ClientError::Network("the enrolment thread stopped".into()))?
}

impl Client {
    /// Opens every account in the data directory and starts its engine. An account whose
    /// database or key cannot be opened is skipped and logged, not deleted: the keystore may
    /// be locked before the device's first unlock (spec 5.3).
    ///
    /// # Errors
    /// If the data directory cannot be read.
    pub fn start(config: ClientConfig) -> Result<Self> {
        let folder = config.data_dir.join(ACCOUNTS);
        std::fs::create_dir_all(&folder).map_err(|e| ClientError::Storage(e.to_string()))?;
        let client = Self {
            appearance: Appearance::open(&config.data_dir),
            updates: Updates::open(&config.data_dir),
            config,
            accounts: Arc::new(Mutex::new(BTreeMap::new())),
            threads: Mutex::new(Vec::new()),
        };
        let entries =
            std::fs::read_dir(&folder).map_err(|e| ClientError::Storage(e.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|e| ClientError::Storage(e.to_string()))?;
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if Uuid::parse_str(&id).is_err() {
                continue;
            }
            if let Err(error) = client.open(&id) {
                tracing::error!(account = %id, %error, "an account could not be opened");
            }
        }
        Ok(client)
    }

    /// How the app looks on this device (decision 0046).
    ///
    /// # Errors
    /// Only if a thread panicked while holding the settings.
    pub fn appearance(&self) -> Result<AppearanceView> {
        self.appearance.get()
    }

    /// Saves how the app looks on this device, and tells the UI if that changed it.
    ///
    /// # Errors
    /// If a theme or accent id is not of the form one takes, or the settings cannot be saved.
    pub fn set_appearance(&self, settings: AppearanceView) -> Result<()> {
        if self.appearance.set(settings)? {
            (self.config.on_change)(Change::Appearance);
        }
        Ok(())
    }

    /// Which releases this device takes (decision 0050).
    ///
    /// # Errors
    /// Only if a thread panicked while holding the settings.
    pub fn update_settings(&self) -> Result<UpdateSettings> {
        self.updates.get()
    }

    /// Saves which releases this device takes; whether that changed them. The app's updater,
    /// which alone reads them, is told by the app.
    ///
    /// # Errors
    /// If the settings cannot be saved.
    pub fn set_update_settings(&self, settings: UpdateSettings) -> Result<bool> {
        self.updates.set(settings)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Accounts>> {
        self.accounts
            .lock()
            .map_err(|_| ClientError::Storage("the account list's lock was poisoned".into()))
    }

    fn wipe_plan(&self, id: &str) -> Wipe {
        Wipe {
            folder: self.config.data_dir.join(ACCOUNTS).join(id),
            secrets: Arc::clone(&self.config.secrets),
            vault: Arc::clone(&self.config.vault),
            database_secret: database_secret(id),
            key_label: key_label(id),
            push: None,
        }
    }

    fn open(&self, id: &str) -> Result<AccountHandle> {
        let mut wipe = self.wipe_plan(id);
        let key = self
            .config
            .secrets
            .get(&wipe.database_secret)?
            .ok_or_else(|| ClientError::Storage("the database's key is missing".into()))?;
        let store = LocalStore::open(&wipe.folder, &key)?;
        let Some(record) = store.account()? else {
            return Err(ClientError::NoAccount);
        };
        // What the extension signs in with, kept as the account opens: after enrolment, and at
        // each launch, which also brings in a new org name (decision 0144). Forgotten with the
        // account.
        if let Some(push) = &self.config.push_accounts {
            let device = record.device;
            if let Err(error) = push.put(&crate::push::PushAccount {
                account: id.to_owned(),
                record,
            }) {
                tracing::warn!(%error, account = id, "keeping the account for push");
            }
            wipe.push = Some((Arc::clone(push), device));
        }
        // An account the engine wiped after a revocation leaves the list before the UI hears.
        let accounts = Arc::downgrade(&self.accounts);
        let on_change = Arc::clone(&self.config.on_change);
        let on_change: Arc<dyn Fn(Change) + Send + Sync> = Arc::new(move |change: Change| {
            if let Change::AccountRemoved { account, .. } = &change
                && let Some(accounts) = accounts.upgrade()
                && let Ok(mut accounts) = accounts.lock()
            {
                accounts.remove(account);
            }
            on_change(change);
        });
        let (handle, ended) = crate::engine::spawn(id.to_owned(), store, wipe, on_change)?;
        if let Ok(mut threads) = self.threads.lock() {
            // Threads that have already ended, after a removal or revocation, are let go.
            threads.retain(|t| matches!(t.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
            threads.push(ended);
        }
        self.lock()?.insert(id.to_owned(), handle.clone());
        Ok(handle)
    }

    /// Looks up the org at `address` before enrolling (spec 5.2), so the user can check its
    /// name and key fingerprint.
    ///
    /// # Errors
    /// If the address is not valid, or the server cannot be reached or is not trusted.
    pub async fn preview(
        &self,
        address: &str,
        extra_roots: Vec<Vec<u8>>,
        connect_to: Option<SocketAddr>,
    ) -> Result<OrgPreview> {
        let endpoint = endpoint(address, extra_roots, connect_to)?;
        let info = crate::discovery::discover(&endpoint).await?;
        Ok(OrgPreview {
            host: endpoint.host,
            name: info.name,
            fingerprint: info.signing_key_fingerprint,
        })
    }

    /// Enrols this device in an org with an invitation's code (spec 5.3), and starts the new
    /// account. Nothing is left behind if it fails.
    ///
    /// # Errors
    /// [`ClientError::OrgKeyMismatch`] if the server does not hold the key the user confirmed;
    /// [`ClientError::Refused`] if the code is refused; or if the key, the keystore or the
    /// network fails.
    pub async fn enrol(&self, request: EnrolRequest) -> Result<AccountView> {
        let code = EnrolmentCode::parse(&request.code)
            .map_err(|_| ClientError::NotAllowed("that is not an enrolment code".into()))?;
        let endpoint = endpoint(&request.address, request.extra_roots, request.connect_to)?;
        let id = Uuid::now_v7().to_string();
        let wipe = self.wipe_plan(&id);
        let result = self
            .enrol_as(
                &id,
                &wipe,
                endpoint,
                code,
                request.fingerprint,
                request.device_name,
            )
            .await;
        match result {
            Ok(handle) => handle.call(|shared| shared.view()).await,
            Err(error) => {
                if let Err(cleanup) = wipe.run() {
                    tracing::error!(%cleanup, "cleaning up after a failed enrolment");
                }
                Err(error)
            }
        }
    }

    async fn enrol_as(
        &self,
        id: &str,
        wipe: &Wipe,
        endpoint: Endpoint,
        code: EnrolmentCode,
        fingerprint: String,
        device_name: String,
    ) -> Result<AccountHandle> {
        let vault = Arc::clone(&self.config.vault);
        let label = wipe.key_label.clone();
        let target = endpoint.clone();
        // The key is made, and used to enrol, on a thread of its own: it never crosses
        // threads. The engine finds it again by its label.
        let enrolled = on_local_thread(move || async move {
            let key = vault.create(&label)?;
            let connection = Connection::open(&target).await?;
            connection
                .enrol(
                    &fingerprint,
                    &code,
                    key.as_ref(),
                    &device_name,
                    crate::this_platform(),
                )
                .await
        })
        .await?;
        let name = crate::discovery::discover(&endpoint)
            .await
            .map(|info| info.name)
            .unwrap_or_default();
        let secret = Secret::random()?;
        self.config.secrets.put(&wipe.database_secret, &secret)?;
        let store = LocalStore::open(&wipe.folder, &secret)?;
        store.set_account(&AccountRecord {
            org: enrolled.org,
            org_name: name,
            host: endpoint.host,
            port: endpoint.port,
            connect_to: endpoint.connect_to,
            extra_roots: endpoint.extra_roots,
            org_key: enrolled.org_key.as_bytes().to_vec(),
            device: enrolled.device,
            user: enrolled.user,
            user_name: String::new(),
            pending: enrolled.pending,
        })?;
        drop(store);
        tracing::info!(account = %id, org = %enrolled.org, device = %enrolled.device, "enrolled");
        self.open(id)
    }

    /// Every account, as the UI lists them.
    ///
    /// # Errors
    /// If an account's store cannot be read.
    pub async fn accounts(&self) -> Result<Vec<AccountView>> {
        let handles: Vec<AccountHandle> = self.lock()?.values().cloned().collect();
        let mut views = Vec::new();
        for handle in handles {
            match handle.call(|shared| shared.view()).await {
                Ok(view) => views.push(view),
                Err(ClientError::NoAccount) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(views)
    }

    /// One account.
    ///
    /// # Errors
    /// [`ClientError::NoAccount`] if there is none with this id.
    pub fn account(&self, id: &str) -> Result<Account> {
        self.lock()?
            .get(id)
            .cloned()
            .map(|handle| Account { handle })
            .ok_or(ClientError::NoAccount)
    }

    /// Removes an account from this device: stops it and deletes its data and keys
    /// (spec 5.11: "signing out ... deletes the data concerned"). The device stays enrolled on
    /// the server until an admin, or the user from another device, revokes it.
    ///
    /// # Errors
    /// If the data or keys cannot be deleted.
    pub async fn remove(&self, id: &str) -> Result<()> {
        self.remove_as(id, "removed").await
    }

    /// Takes back this device's request to join an org that approves each new device, while
    /// it waits (spec 5.3, 10.2): the server removes it from the org's devices, and the
    /// account is removed here.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the device is not waiting; [`ClientError::Refused`] if
    /// the server says it is not; or if the server cannot be reached, in which case nothing
    /// changes.
    pub async fn withdraw_request(&self, id: &str) -> Result<()> {
        let handle = self
            .lock()?
            .get(id)
            .cloned()
            .ok_or(ClientError::NoAccount)?;
        handle
            .call_async(|shared| async move { shared.withdraw().await })
            .await?;
        self.remove_as(id, "withdrawn").await
    }

    async fn remove_as(&self, id: &str, reason: &str) -> Result<()> {
        let handle = self.lock()?.remove(id).ok_or(ClientError::NoAccount)?;
        let device = handle
            .call(|shared| {
                let device = shared.view().ok().map(|view| view.device);
                shared.close();
                Ok(device)
            })
            .await?;
        handle.stop();
        let mut wipe = self.wipe_plan(id);
        // What the extension signs in with goes with the account (decision 0144).
        if let (Some(push), Some(device)) = (&self.config.push_accounts, device)
            && let Ok(device) = Uuid::parse_str(&device)
        {
            wipe.push = Some((
                Arc::clone(push),
                scribant_model::DeviceId::from_uuid(device),
            ));
        }
        wipe.run()?;
        (self.config.on_change)(Change::AccountRemoved {
            account: id.to_owned(),
            reason: reason.to_owned(),
        });
        Ok(())
    }
}

/// One account, and what the UI can ask of it.
#[derive(Debug, Clone)]
pub struct Account {
    pub(crate) handle: AccountHandle,
}

pub(crate) fn parse_id(id: &str) -> Result<ObjectId> {
    id.parse()
        .map_err(|_| ClientError::NotAllowed(format!("{id:?} is not an object id")))
}

fn parse_kind(kind: &str) -> Result<String> {
    kind.parse::<scribant_model::TypeName>()
        .map(|k| k.as_str().to_owned())
        .map_err(|_| ClientError::NotAllowed(format!("{kind:?} is not a kind of annotation")))
}

fn parse_mutation(id: &str) -> Result<Uuid> {
    Uuid::parse_str(id).map_err(|_| ClientError::NotAllowed(format!("{id:?} is not a change id")))
}

impl Account {
    /// The account's local id.
    #[must_use]
    pub fn id(&self) -> &str {
        self.handle.id()
    }

    /// The account, as the UI lists it.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn view(&self) -> Result<AccountView> {
        self.handle.call(|shared| shared.view()).await
    }

    /// The directory, once the server has sent it.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn directory(&self) -> Result<Option<DirectoryView>> {
        self.handle
            .call(|shared| shared.with_store(|s| s.directory()))
            .await
    }

    pub(crate) async fn user(&self) -> Result<PrincipalId> {
        self.handle.call(|shared| Ok(shared.record()?.user)).await
    }

    /// The objects in `parent`, with the user's pending changes shown.
    ///
    /// # Errors
    /// If `parent` is not an id, the store cannot be read, or the account is gone.
    pub async fn children(&self, parent: &str, include_trashed: bool) -> Result<Vec<ObjectView>> {
        let parent = parse_id(parent)?;
        let user = self.user().await?;
        self.handle
            .call(move |shared| {
                shared.with_store(|s| s.children_view(parent, user, include_trashed))
            })
            .await
    }

    /// One object, with the user's pending changes shown.
    ///
    /// # Errors
    /// If `id` is not an id, the store cannot be read, or the account is gone.
    pub async fn object(&self, id: &str) -> Result<Option<ObjectView>> {
        let id = parse_id(id)?;
        let user = self.user().await?;
        self.handle
            .call(move |shared| shared.with_store(|s| s.object_view(id, user)))
            .await
    }

    /// What this device holds, for measuring it.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn holdings(&self) -> Result<crate::store::Holdings> {
        self.handle
            .call(|shared| shared.with_store(|s| s.holdings()))
            .await
    }

    /// The outbox.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn outbox(&self) -> Result<Vec<OutboxEntryView>> {
        self.handle
            .call(|shared| shared.with_store(|s| s.outbox_view()))
            .await
    }

    /// Takes the refused changes this run undid that `about` names, by the change's id or its
    /// object's, or every one for `None`: what a caller with no screen, such as the CLI, says
    /// when its change did not happen (decision 0148). The last 256 are kept until taken.
    ///
    /// # Errors
    /// If the account is gone.
    pub async fn take_undone(&self, about: Option<String>) -> Result<Vec<UndoneView>> {
        self.handle
            .call(move |shared| Ok(shared.take_undone(about.as_deref())))
            .await
    }

    /// Writes `op` to the outbox and wakes the sender (spec 5.7).
    pub(crate) async fn enqueue(&self, op: Op) -> Result<Uuid> {
        self.enqueue_replacing(op, |_| false).await
    }

    /// [`Account::enqueue`], first dropping earlier changes `op` makes pointless (see
    /// [`LocalStore::enqueue_replacing`]).
    pub(crate) async fn enqueue_replacing(
        &self,
        op: Op,
        replaces: impl Fn(&Op) -> bool + Send + 'static,
    ) -> Result<Uuid> {
        self.handle
            .call(move |shared| {
                let (id, touched) = shared.with_store(|s| {
                    let id = s.enqueue_replacing(op, replaces)?;
                    // What it shows as, and what it replaced, which is in the same place.
                    let touched = match s.entry(id)? {
                        Some(entry) => crate::touched::Touched::by_mutations(s, [&entry.mutation])?,
                        None => crate::touched::Touched::everything(),
                    };
                    Ok((id, touched))
                })?;
                shared.wake_outbox();
                shared.changed_touching(
                    Change::Outbox {
                        account: shared.view()?.id,
                    },
                    touched.clone(),
                );
                shared.changed_touching(
                    Change::Objects {
                        account: shared.view()?.id,
                    },
                    touched,
                );
                Ok(id)
            })
            .await
    }

    /// The version of `object` the server last sent, which a change is based on; 0 for an
    /// object created here and not yet confirmed (the outbox rebases it, spec 5.7).
    pub(crate) async fn base(&self, object: ObjectId) -> Result<u64> {
        self.handle
            .call(move |shared| {
                shared.with_store(|s| Ok(s.object(object)?.map_or(0, |o| o.version)))
            })
            .await
    }

    /// Creates a space in the org root (spec 4.3). Returns the new space's id. A restricted
    /// space does not inherit grants from its container (spec 4.10); in the root there are
    /// none to copy, so only its own grants reach it.
    ///
    /// # Errors
    /// If the directory has not arrived yet, so the root is unknown, or the outbox cannot be
    /// written.
    pub async fn create_space(
        &self,
        name: &str,
        description: Option<&str>,
        restricted: bool,
    ) -> Result<String> {
        let root = self
            .directory()
            .await?
            .and_then(|d| d.root().map(str::to_owned))
            .ok_or_else(|| {
                ClientError::NotAllowed("the org's directory has not arrived yet".into())
            })?;
        let mut body = serde_json::Map::new();
        body.insert("name".into(), name.trim().into());
        if let Some(description) = description.filter(|d| !d.trim().is_empty()) {
            body.insert("description".into(), description.trim().into());
        }
        let object = ObjectId::from_uuid(Uuid::now_v7());
        self.enqueue(Op::Create {
            object,
            type_name: builtin::space().as_str().to_owned(),
            parent: parse_id(&root)?,
            body: serde_json::Value::Object(body),
            owner: None,
            inherits: !restricted,
            classification: None,
            retention_class: None,
        })
        .await?;
        Ok(object.to_string())
    }

    /// Changes body fields of an object; a null value removes a field.
    ///
    /// # Errors
    /// If `object` is not an id or the outbox cannot be written.
    pub async fn update(
        &self,
        object: &str,
        patch: serde_json::Map<String, serde_json::Value>,
    ) -> Result<()> {
        let object = parse_id(object)?;
        let base = self.base(object).await?;
        self.enqueue(Op::Update {
            object,
            base,
            patch,
        })
        .await
        .map(drop)
    }

    /// Moves an object to the trash.
    ///
    /// # Errors
    /// If `object` is not an id or the outbox cannot be written.
    pub async fn trash(&self, object: &str) -> Result<()> {
        let object = parse_id(object)?;
        let base = self.base(object).await?;
        self.enqueue(Op::Trash { object, base }).await.map(drop)
    }

    /// Brings an object back from the trash.
    ///
    /// # Errors
    /// If `object` is not an id or the outbox cannot be written.
    pub async fn restore(&self, object: &str) -> Result<()> {
        let object = parse_id(object)?;
        let base = self.base(object).await?;
        self.enqueue(Op::Restore { object, base }).await.map(drop)
    }

    /// Grants `principal`, a person or group, a role on an object (spec 4.10), such as
    /// `coldline.viewer`. The server allows only roles whose verbs the user holds there.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn grant(&self, object: &str, principal: &str, role: &str) -> Result<()> {
        let object = parse_id(object)?;
        let principal = principal.parse().map_err(|_| {
            ClientError::NotAllowed(format!("{principal:?} is not a person or group id"))
        })?;
        self.enqueue(Op::Grant {
            object,
            principal,
            role: role.trim().to_owned(),
            expires_at: None,
            reason: String::new(),
        })
        .await
        .map(drop)
    }

    /// Removes a grant from an object.
    ///
    /// # Errors
    /// If an id is not valid or the outbox cannot be written.
    pub async fn revoke(&self, object: &str, grant: &str) -> Result<()> {
        let object = parse_id(object)?;
        let grant = Uuid::parse_str(grant)
            .map_err(|_| ClientError::NotAllowed(format!("{grant:?} is not a grant id")))?;
        self.enqueue(Op::Revoke { object, grant }).await.map(drop)
    }

    /// Sets the user's annotation of `kind` on an object, or the object's for a kind with one
    /// per object (decision 0028): a reaction, a saved item, a pin. `key` tells apart several
    /// of one kind, such as which emoji; it is empty for a kind without keys. Setting it again
    /// replaces it; the last one set wins.
    ///
    /// # Errors
    /// If `object` is not an id, `kind` is not a kind's name, or the outbox cannot be written.
    pub async fn annotate(
        &self,
        object: &str,
        kind: &str,
        key: &str,
        value: serde_json::Value,
    ) -> Result<()> {
        let object = parse_id(object)?;
        self.enqueue(Op::Annotate {
            object,
            kind: parse_kind(kind)?,
            key: key.to_owned(),
            value,
        })
        .await
        .map(drop)
    }

    /// Removes an annotation: the user's own, or the object's for a kind with one per object,
    /// when `holder` is `None`; otherwise `holder`'s shared one, which needs `manage` on the
    /// object.
    ///
    /// # Errors
    /// If an id or the kind is not valid, or the outbox cannot be written.
    pub async fn clear_annotation(
        &self,
        object: &str,
        kind: &str,
        key: &str,
        holder: Option<&str>,
    ) -> Result<()> {
        let object = parse_id(object)?;
        let holder = holder
            .map(|h| {
                h.parse()
                    .map_err(|_| ClientError::NotAllowed(format!("{h:?} is not a person id")))
            })
            .transpose()?;
        self.enqueue(Op::ClearAnnotation {
            object,
            kind: parse_kind(kind)?,
            key: key.to_owned(),
            holder,
        })
        .await
        .map(drop)
    }

    /// The annotations on an object the user may see, with their pending changes shown.
    ///
    /// # Errors
    /// If `object` is not an id, the store cannot be read, or the account is gone.
    pub async fn annotations(&self, object: &str) -> Result<Vec<AnnotationView>> {
        let object = parse_id(object)?;
        let user = self.user().await?;
        self.handle
            .call(move |shared| shared.with_store(|s| s.annotations_view(object, user)))
            .await
    }

    /// The grants made on an object itself, from the server: inherited ones are on its
    /// ancestors. Needs the device to be online.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user cannot view
    /// the object.
    pub async fn grants(&self, object: &str) -> Result<Vec<GrantView>> {
        let object = parse_id(object)?;
        self.handle
            .call_async(move |shared| async move {
                let objects = shared.online()?;
                let mut request = objects.grants_request();
                request.get().set_id(object.as_uuid().as_bytes());
                let response = request.send().promise.await?;
                response
                    .get()?
                    .get_grants()?
                    .iter()
                    .map(crate::wire::grant)
                    .collect()
            })
            .await
    }

    /// Discards a refused change, or one waiting for a file to upload. The files it alone
    /// named stop uploading (decision 0076).
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the change is not refused or waiting for a file.
    pub async fn discard(&self, change: &str) -> Result<()> {
        let id = parse_mutation(change)?;
        let orphaned = self
            .handle
            .call(move |shared| {
                let orphaned = shared.with_store(|s| {
                    let before = s.files_named()?;
                    s.discard(id)?;
                    let after = s.files_named()?;
                    Ok(before.difference(&after).cloned().collect::<Vec<_>>())
                })?;
                shared.changed(Change::Outbox {
                    account: shared.view()?.id,
                });
                Ok(orphaned)
            })
            .await?;
        for file in orphaned {
            self.cancel_attachment(&file).await?;
        }
        Ok(())
    }

    /// Connects again now, without waiting for the back-off.
    pub fn reconnect(&self) {
        self.handle.reconnect();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn org_addresses_parse() {
        let e = endpoint("Scribant.Example.gov", Vec::new(), None).unwrap();
        assert_eq!((e.host.as_str(), e.port), ("scribant.example.gov", 443));
        let e = endpoint(" acme.example:8443 ", Vec::new(), None).unwrap();
        assert_eq!((e.host.as_str(), e.port), ("acme.example", 8443));
        assert!(endpoint("acme.example:http", Vec::new(), None).is_err());
        assert!(endpoint("https://acme.example", Vec::new(), None).is_err());
        assert!(endpoint("", Vec::new(), None).is_err());
    }

    #[test]
    fn a_change_of_appearance_is_kept_and_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let changes = Arc::new(Mutex::new(Vec::new()));
        let start = || {
            let secrets: Arc<dyn SecretStore> = Arc::new(crate::secrets::MemorySecrets::default());
            let heard = Arc::clone(&changes);
            Client::start(ClientConfig {
                data_dir: dir.path().to_owned(),
                vault: Arc::new(crate::keys::SoftwareVault::new(Arc::clone(&secrets))),
                secrets,
                on_change: Arc::new(move |change| heard.lock().unwrap().push(change)),
                push_accounts: None,
            })
            .unwrap()
        };
        let client = start();
        let compact = AppearanceView {
            density: crate::appearance::Density::Compact,
            ..client.appearance().unwrap()
        };
        client.set_appearance(compact.clone()).unwrap();
        client.set_appearance(compact.clone()).unwrap();
        assert_eq!(*changes.lock().unwrap(), vec![Change::Appearance]);
        drop(client);
        assert_eq!(start().appearance().unwrap(), compact);
    }
}
