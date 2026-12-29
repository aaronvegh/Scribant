//! The client as the app runs it, and what the tests ask of it.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use scribant_client_core::push::{MemoryPushAccounts, PushAccounts};
use scribant_client_core::secrets::{MemorySecrets, SecretStore};
use scribant_client_core::view::{AccountView, Change, ConnectionView, ObjectView, Refusal};
use scribant_client_core::{Account, Client, ClientConfig, EnrolRequest, KeyVault, SoftwareVault};
use scribant_model::{EnrolmentCode, ObjectId, PrincipalId, builtin};
use scribant_store::NewObject;
use serde_json::json;

use super::{NEXT, World};

/// How long anything may take to arrive.
/// Generous, since every wait ends as soon as what it waits for happens: CI runs three test
/// binaries at a time beside another runner's build, on a VM of six cores (decision 0095).
pub const PATIENCE: Duration = Duration::from_mins(1);

/// One device: a client with its own data folder and keystore.
pub struct Device {
    pub data_dir: std::path::PathBuf,
    pub secrets: Arc<MemorySecrets>,
    pub vault: Arc<SoftwareVault>,
    /// Each account's sign-in details, as a phone keeps them for its extension.
    pub push: Arc<MemoryPushAccounts>,
    pub changes: Arc<Mutex<Vec<Change>>>,
}

impl Device {
    pub fn new(w: &World) -> Self {
        let data_dir = w.dir.join(format!(
            "device-{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let secrets = Arc::new(MemorySecrets::default());
        let vault = Arc::new(SoftwareVault::new(
            Arc::clone(&secrets) as Arc<dyn SecretStore>
        ));
        Self {
            data_dir,
            secrets,
            vault,
            push: Arc::new(MemoryPushAccounts::default()),
            changes: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Starts the client, as the app does at launch.
    pub fn start(&self) -> Client {
        let changes = Arc::clone(&self.changes);
        Client::start(ClientConfig {
            data_dir: self.data_dir.clone(),
            secrets: Arc::clone(&self.secrets) as Arc<dyn SecretStore>,
            vault: Arc::clone(&self.vault) as Arc<dyn KeyVault>,
            on_change: Arc::new(move |change| changes.lock().unwrap().push(change)),
            push_accounts: Some(Arc::clone(&self.push) as Arc<dyn PushAccounts>),
        })
        .unwrap()
    }
}

/// Why the server refused a change to `about`, a change's or an object's id, that the client
/// then undid (decision 0148), once it has. Each is taken once, so the next call waits for the
/// next.
pub async fn undone(account: &Account, about: &str) -> Refusal {
    eventually("a refused change to be undone", || async {
        let mut taken = account.take_undone(Some(about.to_owned())).await.unwrap();
        (!taken.is_empty()).then(|| taken.remove(0).refusal)
    })
    .await
}

/// Enrols `client` with `code`, which invites `user`, connecting to `connect_to`.
pub async fn enrol(
    w: &World,
    client: &Client,
    connect_to: SocketAddr,
    code: &EnrolmentCode,
    user: PrincipalId,
) -> Account {
    let address = format!("{}:{}", w.endpoint.host, w.endpoint.port);
    let preview = client
        .preview(&address, w.endpoint.extra_roots.clone(), Some(connect_to))
        .await
        .unwrap();
    assert_eq!(preview.name, "Acme");
    let view = client
        .enrol(EnrolRequest {
            address,
            fingerprint: preview.fingerprint,
            code: code.to_string(),
            device_name: "A Mac".into(),
            extra_roots: w.endpoint.extra_roots.clone(),
            connect_to: Some(connect_to),
        })
        .await
        .unwrap();
    assert_eq!(view.org_name, "Acme");
    assert_eq!(view.user, user.to_string());
    client.account(&view.id).unwrap()
}

/// Waits until `check` passes, or fails the test after [`PATIENCE`].
pub async fn eventually<T, F, Fut>(what: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        if let Some(value) = check().await {
            return value;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn status(account: &Account) -> AccountView {
    account.view().await.unwrap()
}

pub async fn live(account: &Account) -> AccountView {
    eventually("the account to be live", || async {
        let view = status(account).await;
        (view.connection == ConnectionView::Live).then_some(view)
    })
    .await
}

pub async fn offline(account: &Account) {
    eventually("the account to be offline", || async {
        matches!(
            status(account).await.connection,
            ConnectionView::Offline { .. }
        )
        .then_some(())
    })
    .await;
}

/// Opens the place `id` as a screen does, by watching whether it is on the device, and waits
/// until the device holds it (decision 0184).
pub async fn open(account: &Account, id: ObjectId) {
    let query = scribant_client_core::live::LiveQuery::Holding { id: id.to_string() };
    account.watch(query.clone()).await.unwrap();
    eventually("the place opened to be held", || async {
        match account.read(query.clone()).await.unwrap() {
            scribant_client_core::live::LiveResult::Holding(h)
                if h.state == scribant_client_core::view::HoldingState::Held =>
            {
                Some(())
            }
            _ => None,
        }
    })
    .await;
}

/// Whether the directory names `id`: a container the user can see, held or not.
pub async fn named(account: &Account, id: &str) -> bool {
    account
        .directory()
        .await
        .unwrap()
        .is_some_and(|d| d.navigation.iter().any(|e| e.id == id))
}

/// Whether the place `id` is on the device, without opening it.
pub async fn holding(account: &Account, id: ObjectId) -> scribant_client_core::view::HoldingState {
    let query = scribant_client_core::live::LiveQuery::Holding { id: id.to_string() };
    match account.read(query).await.unwrap() {
        scribant_client_core::live::LiveResult::Holding(h) => h.state,
        other => panic!("{other:?}"),
    }
}

/// Waits until every change has been sent and is final.
pub async fn settled(account: &Account) {
    eventually("the outbox to empty", || async {
        let view = status(account).await;
        (view.connection == ConnectionView::Live && view.pending == 0).then_some(())
    })
    .await;
}

pub fn name(o: &ObjectView) -> &str {
    o.body["name"].as_str().unwrap_or_default()
}

/// The names of what the device shows in `root`: what it holds there, with the user's changes,
/// and the containers the directory names there, which it need not hold (decision 0184).
pub async fn names(account: &Account, root: ObjectId) -> Vec<String> {
    let held = account.children(&root.to_string(), false).await.unwrap();
    let mut names: Vec<String> = held
        .iter()
        .map(|o| name(o).to_owned())
        // The fixed containers, such as Attachments, have no names.
        .filter(|n| !n.is_empty())
        .collect();
    let parent = root.to_string();
    if let Some(directory) = account.directory().await.unwrap() {
        for entry in directory.navigation {
            // What the device holds shows as it holds it, with the user's changes.
            if entry.parent.as_deref() == Some(parent.as_str())
                && !entry.name.is_empty()
                && !held.iter().any(|o| o.id == entry.id)
            {
                names.push(entry.name);
            }
        }
    }
    names.sort();
    names
}

pub async fn server_names(w: &World) -> Vec<String> {
    let mut names: Vec<String> = w
        .store
        .children(&w.ada, w.root, false)
        .await
        .unwrap()
        .iter()
        .map(|o| o.body["name"].as_str().unwrap_or_default().to_owned())
        // The fixed containers, such as Attachments, have no names.
        .filter(|n| !n.is_empty())
        .collect();
    names.sort();
    names
}

pub async fn server_space(w: &World, name: &str) -> ObjectId {
    w.store
        .create(&w.ada, {
            // Restricted, so only the test's own grants reach it: an open space
            // would also give All Members Contributor (decision 0061).
            let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": name }));
            new.inherits = false;
            new
        })
        .await
        .unwrap()
        .id
}

pub fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|&n| n.to_owned()).collect();
    names.sort();
    names
}
