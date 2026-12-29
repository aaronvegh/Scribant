//! Cap'n Proto schemas for the client–server protocol, and the code generated from them (spec
//! 5.5, decision 0010).
//!
//! Used by: Server, client core.
//!
//! - `schema/scribant.capnp` is the protocol. The Rust code generated from it is checked in at
//!   `src/generated`; `scripts/gen-capnp.sh` regenerates it, and CI fails if it is stale.
//! - [`wire`] carries RPC over WebSocket binary frames (decision 0003).
//! - [`signin`] is what a device signs to sign in (spec 5.3).
//! - [`convert`] moves model values in and out of messages.
//! - [`range`] reads HTTP `Range` headers, for file downloads on the server and file views in
//!   the client (spec 5.9).

pub mod convert;
pub mod range;
pub mod signin;
pub mod wire;

/// The code generated from `schema/scribant.capnp`.
#[allow(
    missing_docs,
    unreachable_pub,
    clippy::all,
    clippy::pedantic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "generated code"
)]
#[rustfmt::skip]
pub mod scribant_capnp {
    include!("generated/scribant_capnp.rs");
}

/// The protocol version this build speaks.
pub const PROTOCOL_VERSION: &str = "0.1";
