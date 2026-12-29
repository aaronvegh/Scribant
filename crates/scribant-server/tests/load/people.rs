//! The people: each on a device of their own. Some run the client core as the app runs it;
//! the rest are light devices, which make the same calls but keep nothing (see `light`).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use scribant_client_core::secrets::{MemorySecrets, SecretStore};
use scribant_client_core::view::{Change, ConnectionView};
use scribant_client_core::{Account, Client, ClientConfig, EnrolRequest, KeyVault, SoftwareVault};
use scribant_model::{EnrolmentCode, PrincipalId};
use tokio::sync::Notify;
use tokio::time::Instant;

use super::light;
use super::server::Instance;

/// How long a device may take to sign in and catch up, and a change to be answered.
pub const PATIENCE: Duration = Duration::from_mins(1);

/// A message a person waits to see arrive on their device, posted by someone else.
pub struct Awaited {
    pub message: String,
    /// When its writer sent it.
    pub sent: Instant,
}

pub struct Person {
    pub index: usize,
    pub name: String,
    pub id: PrincipalId,
    /// The team they are in, by its place in the org's teams.
    pub team: usize,
    data_dir: std::path::PathBuf,
    secrets: Arc<MemorySecrets>,
    vault: Arc<SoftwareVault>,
    /// The device's client and account, while it runs, for a person on the client core.
    device: Mutex<Option<(Client, Account)>>,
    /// The device, for a person on a light one.
    pub light: Option<light::Device>,
    /// Counts the device's starts: what an account handle from before a restart was for.
    pub generation: AtomicU64,
    /// Whether the device is running and live, and not being restarted.
    pub steady: AtomicBool,
    /// Woken when the device's outbox changes, and when objects arrive on it.
    pub outbox: Arc<Notify>,
    pub objects: Arc<Notify>,
    /// Messages others posted that this person's device is to show.
    pub awaited: Mutex<Vec<Awaited>>,
}

impl Person {
    pub fn new(
        instance: &Instance,
        index: usize,
        name: String,
        id: PrincipalId,
        team: usize,
        full: bool,
    ) -> Self {
        let secrets = Arc::new(MemorySecrets::default());
        let vault = Arc::new(SoftwareVault::new(
            Arc::clone(&secrets) as Arc<dyn SecretStore>
        ));
        Self {
            index,
            name,
            id,
            team,
            data_dir: instance.dir.join(format!("device-{index}")),
            secrets,
            vault,
            device: Mutex::new(None),
            light: (!full).then(|| light::Device::new(index)),
            generation: AtomicU64::new(0),
            steady: AtomicBool::new(false),
            outbox: Arc::new(Notify::new()),
            objects: Arc::new(Notify::new()),
            awaited: Mutex::new(Vec::new()),
        }
    }

    /// Starts the device's client, as the app does at launch.
    fn start_client(&self) -> Client {
        let (outbox, objects) = (Arc::clone(&self.outbox), Arc::clone(&self.objects));
        Client::start(ClientConfig {
            data_dir: self.data_dir.clone(),
            secrets: Arc::clone(&self.secrets) as Arc<dyn SecretStore>,
            vault: Arc::clone(&self.vault) as Arc<dyn KeyVault>,
            on_change: Arc::new(move |change| match change {
                Change::Outbox { .. } => outbox.notify_one(),
                Change::Objects { .. } => objects.notify_one(),
                _ => {}
            }),
            push_accounts: None,
        })
        .unwrap()
    }

    /// Enrols the device with `code`, and waits until it is live.
    pub async fn enrol(&self, instance: &Instance, code: &EnrolmentCode) {
        let client = self.start_client();
        let preview = client
            .preview(
                &instance.address(),
                instance.roots.clone(),
                Some(instance.addr),
            )
            .await
            .unwrap();
        let view = client
            .enrol(EnrolRequest {
                address: instance.address(),
                fingerprint: preview.fingerprint,
                code: code.to_string(),
                device_name: format!("{}'s Mac", self.name),
                extra_roots: instance.roots.clone(),
                connect_to: Some(instance.addr),
            })
            .await
            .unwrap();
        let account = client.account(&view.id).unwrap();
        live(&account).await;
        self.generation.fetch_add(1, Ordering::SeqCst);
        *self.device.lock().unwrap() = Some((client, account));
        self.steady.store(true, Ordering::SeqCst);
    }

    /// Enrols a light device with `code`, syncing `scopes`, and waits until it is live.
    pub async fn enrol_light(
        &self,
        threads: &light::Threads,
        instance: &light::Instance,
        code: &EnrolmentCode,
        scopes: Vec<scribant_model::ObjectId>,
    ) {
        let device = self.light.as_ref().unwrap();
        device
            .enrol(
                threads,
                instance,
                code.to_string(),
                self.name.clone(),
                scopes,
            )
            .await
            .unwrap_or_else(|e| panic!("{} could not enrol: {e}", self.name));
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.steady.store(true, Ordering::SeqCst);
    }

    /// The device's account, and which start of the device it belongs to; `None` while it
    /// restarts.
    pub fn account(&self) -> Option<(u64, Account)> {
        let device = self.device.lock().unwrap();
        let (_, account) = device.as_ref()?;
        Some((self.generation.load(Ordering::SeqCst), account.clone()))
    }

    /// Quits the app and opens it again: the device signs in again and catches up from where
    /// it was. Returns how long it took to be live again.
    pub async fn restart(&self) -> Duration {
        self.steady.store(false, Ordering::SeqCst);
        self.awaited.lock().unwrap().clear();
        let old = self.device.lock().unwrap().take();
        if let Some((client, account)) = old {
            drop(account);
            // Shutting down waits for the account's thread to close its store.
            tokio::task::spawn_blocking(move || drop(client))
                .await
                .unwrap();
        }
        let started = Instant::now();
        let client = self.start_client();
        let accounts = client.accounts().await.unwrap();
        let account = client.account(&accounts[0].id).unwrap();
        live(&account).await;
        let took = started.elapsed();
        self.generation.fetch_add(1, Ordering::SeqCst);
        *self.device.lock().unwrap() = Some((client, account));
        self.awaited.lock().unwrap().clear();
        self.steady.store(true, Ordering::SeqCst);
        took
    }

    /// Drops a light device's connection and makes another: it signs in again and catches up
    /// from where it was. Returns how long that took.
    pub async fn reconnect(&self, device: &light::Device) -> Result<Duration, String> {
        self.steady.store(false, Ordering::SeqCst);
        self.awaited.lock().unwrap().clear();
        let started = Instant::now();
        let reconnected = device.reconnect().await;
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.awaited.lock().unwrap().clear();
        self.steady.store(reconnected.is_ok(), Ordering::SeqCst);
        reconnected.map(|()| started.elapsed())
    }

    /// Stops the device.
    pub async fn shut_down(&self) {
        self.steady.store(false, Ordering::SeqCst);
        if let Some(device) = &self.light {
            device.stop();
        }
        let old = self.device.lock().unwrap().take();
        if let Some((client, account)) = old {
            drop(account);
            tokio::task::spawn_blocking(move || drop(client))
                .await
                .unwrap();
        }
    }
}

/// Waits until `account` is connected, caught up, and holds its directory. It asks the device
/// as little as it can while it waits, since the device's one thread is busy catching up.
pub async fn live(account: &Account) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let view = account.view().await.unwrap();
        if view.connection == ConnectionView::Live && account.directory().await.unwrap().is_some() {
            return;
        }
        assert!(
            !matches!(
                view.connection,
                ConnectionView::OrgKeyMismatch | ConnectionView::SignInRefused { .. }
            ),
            "a device could not sign in: {:?}",
            view.connection
        );
        assert!(Instant::now() < deadline, "a device never became live");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
