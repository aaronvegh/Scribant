//! Scribant's SMTP gateway (spec 6.8, decisions 0098 and 0099): mail from the internet,
//! checked for forgery, scored for spam, scanned for malware, sanitised, and delivered to the
//! org's own mailboxes as items from external contacts; and mail going out, composed, signed
//! and sent.
//!
//! It acts for the instance, never for a person, and reaches PostgreSQL only through
//! `scribant-store`, through functions that do nothing but receive mail.

pub mod checks;
pub mod clamav;
pub mod client;
pub mod command;
pub mod compose;
pub mod delivery;
mod lines;
pub mod listener;
pub mod message;
pub mod outbound;
pub mod relay_events;
pub mod reply;
pub mod report;
pub mod sanitise;
pub mod session;
pub mod spam;
