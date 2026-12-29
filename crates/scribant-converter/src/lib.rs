//! Scribant's preview converter (spec 8.4, decision 0110).
//!
//! Files people upload are opened here, never in the server: PDFs, Office files and videos are
//! made into a picture of their first page or frame, and Office files into a PDF for the
//! viewer. The converter runs in a container of its own, with no network, and answers the
//! server over a Unix socket on a volume they share ([`protocol`]). Each file is converted in a
//! sandbox that leaves nothing behind for the next ([`sandbox`]).

pub mod protocol;
pub mod sandbox;
pub mod service;

pub use protocol::{Kind, ProtocolError, Reply, Request};
pub use sandbox::{Sandbox, SandboxError};
