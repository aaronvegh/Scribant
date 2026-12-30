//! Demo servers for the public website (decision 0198).
//!
//! Someone who wants to try the apps gets a server of their own for a day: a small org of
//! made-up people with three months of history, of which they are the Owner. There is a fixed
//! number of places. Each is one server, with a database, files, master key and port of its
//! own, in a container of its own with no way out.
//!
//! - [`places`] is what the desk knows of each place, and what becomes of it: it is built,
//!   waits, is taken for a day, is over, and is built again.
//! - [`making`] empties a place and builds its org, with the fixture's own command (0071).
//! - [`web`] is what the Try page asks: a demo, one's own demo again, and its end.
//! - [`relay`] passes each place's port on to its server, without opening what it carries: TLS
//!   ends in the place, as sign-in needs (0010).
//! - [`place`] runs in a place's container: the server, while the place is taken.
//!
//! The desk alone holds the demo database's administrator password and reaches the internet.
//! It runs nothing of a visitor's, and cannot start containers. It and a place share only two
//! folders: `config`, which the place reads, and `data`, which it writes.

pub mod making;
pub mod place;
pub mod places;
pub mod relay;
pub mod settings;
pub mod web;
