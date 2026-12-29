//! The client's sync engine, local store, outbox and device keys (spec 5.3, 9).
//!
//! Used by: Clients.
//!
//! - Step 6: device keys ([`keys`]), discovery ([`discovery`]), and connecting, enrolling and
//!   signing in with a pinned org key ([`connection`]).
//! - Step 7: the encrypted local store ([`store`]) with its keys in the platform keystore
//!   ([`secrets`]), the outbox ([`outbox`], [`mutation`]), and the views the UI renders
//!   ([`view`]).
//! - Phase 1 step 6: files ([`files`]): uploads that resume, and downloads into the encrypted
//!   cache ([`cache`]).
//! - Phase 1 step 12: how the app looks on this device ([`appearance`]), and which releases it
//!   takes ([`updates`]).

pub mod admin;
pub mod appearance;
pub mod attachments;
pub mod browser;
pub mod cache;
pub mod chat;
pub mod client;
pub mod connection;
pub mod contacts;
pub mod conversations;
pub mod devices;
pub mod discovery;
pub mod document_notes;
pub mod documents;
pub mod engine;
mod error;
pub mod exchange;
pub mod files;
pub mod home;
pub mod issues;
pub mod keys;
pub mod library;
pub mod live;
pub mod mail;
pub use scribant_formats::markdown;
pub mod mutation;
pub mod notifications;
pub mod outbox;
pub mod presence;
pub mod previews;
pub mod push;
pub mod reports;
pub mod scopes;
pub mod search;
pub mod secrets;
mod spaces;
pub mod store;
mod touched;
mod transfer;
pub mod updates;
pub mod verbs;
pub mod view;
mod wire;

use scribant_model::Platform;

pub use client::{Account, Client, ClientConfig, EnrolRequest};
pub use connection::{Connection, Endpoint, Enrolled};
pub use discovery::{OrgInfo, discover};
pub use error::{ClientError, Result};
pub use keys::{DeviceKey, KeyVault, SoftwareKey, SoftwareVault};

/// The platform this client runs on (spec 9.3). An iPad reports iOS here; the app, which can
/// tell them apart, says which when it enrols.
#[must_use]
pub const fn this_platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::MacOs
    } else if cfg!(target_os = "ios") {
        Platform::Ios
    } else if cfg!(target_os = "windows") {
        Platform::Windows
    } else if cfg!(target_os = "android") {
        Platform::Android
    } else {
        Platform::Linux
    }
}
