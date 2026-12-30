//! The website's help form (Phase 4 step 11, decision 0194).
//!
//! A person asks a question on the public website. This service takes it, turns away what
//! a person did not write, and sends the rest as mail to the support address, where it
//! becomes a ticket as any customer's mail does (spec 8.3). It is a service of its own: an
//! instance never takes a request from someone who is not enrolled (spec 2), and takes this
//! as it takes all mail from outside, through its gateway, with every check.
//!
//! - [`question`] reads what the form posts, a question and perhaps a file, and holds it
//!   to its limits.
//! - [`token`] is the form's ticket: given when the page is opened, taken once, and not
//!   before a person could have written anything.
//! - [`mail`] writes the question as a message, from the form's own address, with the
//!   asker's address as where answers go.
//! - [`service`] is the HTTP service, and [`limits`] how much anyone may send.
//!
//! Nothing is kept: a question is in memory until its mail is taken, and the limits count
//! addresses, which are forgotten once they are quiet.

pub mod limits;
pub mod mail;
pub mod question;
pub mod service;
pub mod token;
