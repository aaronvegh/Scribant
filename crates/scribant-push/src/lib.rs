//! Scribant's push relay (spec 5.10, decision 0143).
//!
//! Apple sends pushes only for the app's publisher, so a server, ours or one an org runs
//! itself, sends each through the relay. The relay is given a device's token and two ids, the
//! account's and the notification's, and sends Apple a wake-up holding only those ids. The app's
//! service extension then fetches the notification from the server itself.
//!
//! - [`wire`]: what a server sends the relay, and how it is signed with the server's own key.
//! - [`client`]: what a server uses to register its key and send.
//! - `relay` and `apns`, with the `relay` feature: the relay, and Apple's service as it reaches it.

pub mod client;
pub mod wire;

#[cfg(feature = "relay")]
pub mod apns;
#[cfg(feature = "relay")]
pub mod relay;
