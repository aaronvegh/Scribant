//! A question as mail (decision 0194): from the form's own address, to the support
//! address, with the asker's address as where answers go.
//!
//! The mail is from the form, not from the asker: the form cannot prove who anyone is, and
//! mail that claims an address it cannot speak for is refused as forged, rightly. So it
//! says what is true, that the form sent it, signs it for the form's domain (DKIM), and
//! names the asker in `Reply-To`, which a reply follows. It is composed, signed and
//! delivered by the code that sends a server's own mail.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::pki_types::pem::PemObject as _;
use scribant_model::EmailAddress;
use scribant_smtp::client::{Security, Session};
use scribant_smtp::compose::{self, Message, Named, Part};
use scribant_smtp::outbound::{Deliverer, Delivery, Route};
use serde::Deserialize;

use crate::question::Question;

/// How long the mail's delivery may take before the asker is told to try again: time for a
/// file at its limit to be handed over and scanned.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(90);

/// The most of a question's first line that its subject holds, in characters.
const MAX_SUBJECT_WORDS: usize = 70;

/// The mail's subject: what the question is about, then how it begins.
#[must_use]
pub fn subject(question: &Question) -> String {
    let first = question
        .message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let mut subject = format!("{}: ", question.about.words());
    subject.extend(first.chars().take(MAX_SUBJECT_WORDS));
    if first.chars().count() > MAX_SUBJECT_WORDS {
        subject.push('…');
    }
    subject
}

/// Where the mail goes and who it is from, in the service's settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailConfig {
    /// The support address the questions are sent to.
    pub to: String,
    /// The form's own address, on a domain whose DNS names the key in [`MailConfig::dkim`].
    pub from: String,
    /// The name beside it.
    #[serde(default = "from_name")]
    pub from_name: String,
    /// The server to hand the mail to, when it is not found by the support address's MX
    /// records: a name the service can reach, such as the instance's on a private network.
    pub host: Option<String>,
    /// The port mail is handed over on.
    #[serde(default = "smtp_port")]
    pub port: u16,
    /// The key the mail is signed with. Without one it is not signed, and the support
    /// address's server may hold it as spam.
    pub dkim: Option<DkimConfig>,
    /// The DNS servers asked for MX records, when not the system's. For tests.
    #[serde(default)]
    pub nameservers: Vec<SocketAddr>,
}

fn from_name() -> String {
    "Website help form".to_owned()
}

const fn smtp_port() -> u16 {
    25
}

/// The key the form's mail is signed with.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DkimConfig {
    /// The selector its public half is published under: `<selector>._domainkey.<domain>`.
    pub selector: String,
    /// The private key's file: RSA, PKCS #8, in PEM.
    pub key: PathBuf,
}

/// Why the mailer could not be set up.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// An address in the settings is not an email address.
    #[error("{0:?} is not an email address")]
    Address(String),
    /// The signing key could not be read.
    #[error("the signing key {} could not be read: {reason}", path.display())]
    Key {
        /// The key's file.
        path: PathBuf,
        /// Why.
        reason: String,
    },
    /// No DNS resolver could be made.
    #[error(transparent)]
    Resolver(#[from] scribant_smtp::outbound::ResolverError),
}

/// Why a question was not sent.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// The message could not be written or signed.
    #[error("the message could not be made: {0}")]
    Compose(String),
    /// The support address's server did not take it, this time or ever.
    #[error("the mail was not taken: {0}")]
    NotTaken(String),
}

/// The mail a question is sent as.
///
/// # Errors
/// If writing it fails, which writing to memory does not.
pub fn compose(
    question: &Question,
    from: &Named,
    to: &EmailAddress,
    id: &str,
    now: i64,
) -> std::io::Result<Vec<u8>> {
    // The question first, as it was written; then who asked, for whoever answers.
    let mut text = format!(
        "{}\n\nAsked through the website by {} <{}>.",
        question.message, question.name, question.email
    );
    if let Some(version) = &question.version {
        text.push_str("\nServer version: ");
        text.push_str(version);
    }
    let (body, _) = scribant_model::rich_text::from_plain(&text);
    compose::compose(&Message {
        from: from.clone(),
        to: vec![Named {
            name: None,
            address: to.as_str().to_owned(),
        }],
        cc: Vec::new(),
        reply_to: vec![Named {
            name: Some(question.name.clone()),
            address: question.email.as_str().to_owned(),
        }],
        subject: subject(question),
        body: Some(body),
        date: now,
        message_id: format!("{id}@{}", domain_of(&from.address)),
        in_reply_to: None,
        references: Vec::new(),
        // A person wrote it: it is not marked as sent by itself, which opens no ticket.
        auto: None,
        attachments: question
            .file
            .iter()
            .map(|file| Part {
                name: file.name.clone(),
                media_type: file.media_type.to_owned(),
                content: file.content.clone(),
            })
            .collect(),
        images: Vec::new(),
    })
}

fn domain_of(address: &str) -> &str {
    address.rsplit_once('@').map_or("", |(_, domain)| domain)
}

/// Sends questions as mail.
#[derive(Debug)]
pub struct Mailer {
    from: Named,
    to: EmailAddress,
    dkim: Option<(String, Vec<u8>)>,
    deliverer: Deliverer,
}

impl Mailer {
    /// A mailer for `config`.
    ///
    /// # Errors
    /// If an address is not one, the key cannot be read, or no DNS resolver can be made.
    pub fn new(config: &MailConfig) -> Result<Self, SetupError> {
        let address = |text: &str| {
            EmailAddress::parse(text).map_err(|_| SetupError::Address(text.to_owned()))
        };
        let from = address(&config.from)?;
        let to = address(&config.to)?;
        let dkim = match &config.dkim {
            Some(dkim) => {
                let key =
                    PrivatePkcs8KeyDer::from_pem_file(&dkim.key).map_err(|e| SetupError::Key {
                        path: dkim.key.clone(),
                        reason: e.to_string(),
                    })?;
                Some((dkim.selector.clone(), key.secret_pkcs8_der().to_vec()))
            }
            None => None,
        };
        let hello = from.domain().to_owned();
        let route = match &config.host {
            Some(host) => Route::Relay {
                host: host.clone(),
                port: config.port,
                session: Session {
                    hello,
                    server: host.clone(),
                    security: Security::Opportunistic,
                    credentials: None,
                },
            },
            None => Route::Direct {
                port: config.port,
                hello,
            },
        };
        Ok(Self {
            from: Named {
                name: Some(config.from_name.clone()),
                address: from.as_str().to_owned(),
            },
            to,
            dkim,
            deliverer: Deliverer::new(route, &config.nameservers)?,
        })
    }

    /// Whether the mail is signed.
    #[must_use]
    pub const fn signs(&self) -> bool {
        self.dkim.is_some()
    }

    /// Sends `question` at `now`, in seconds since 1970, and waits until the support
    /// address's server has taken it.
    ///
    /// # Errors
    /// If it was not taken; the asker is told to try again, since nothing is kept to send
    /// later.
    pub async fn send(&self, question: &Question, now: i64) -> Result<(), SendError> {
        let id = uuid::Uuid::now_v7().to_string();
        let mut message = compose(question, &self.from, &self.to, &id, now)
            .map_err(|e| SendError::Compose(e.to_string()))?;
        if let Some((selector, key)) = &self.dkim {
            message = compose::sign(&message, domain_of(&self.from.address), selector, key)
                .map_err(|e| SendError::Compose(e.to_string()))?;
        }
        let to = [self.to.as_str().to_owned()];
        let deliver = self.deliverer.deliver(&self.from.address, &to, &message);
        let done = tokio::time::timeout(DELIVERY_TIMEOUT, deliver)
            .await
            .map_err(|_| SendError::NotTaken("the server took too long".to_owned()))?;
        match done.into_iter().next() {
            Some(Delivery::Sent(_)) => Ok(()),
            Some(Delivery::Deferred(reason) | Delivery::Failed { reason, .. }) => {
                Err(SendError::NotTaken(reason))
            }
            None => Err(SendError::NotTaken("nothing was tried".to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::question::{About, Attached};

    fn question() -> Question {
        Question {
            name: "Kim Lee".into(),
            email: EmailAddress::parse("kim@far.example").unwrap(),
            about: About::Installing,
            message: "It stops at step 3.\nPort 443 is in use.\n\nWhat do I change?".into(),
            version: Some("0.4.0".into()),
            file: Some(Attached {
                name: "server.log".into(),
                media_type: "text/plain",
                content: b"listening\n".to_vec(),
            }),
        }
    }

    #[test]
    fn a_question_is_mail_from_the_form_that_answers_go_to_the_asker_of() {
        let from = Named {
            name: Some("Website help form".into()),
            address: "form@site.example".into(),
        };
        let to = EmailAddress::parse("help@acme.example").unwrap();
        let raw = compose(&question(), &from, &to, "id-1", 1_800_000_000).unwrap();
        let read = scribant_smtp::message::read(&raw).unwrap();
        let sender = read.from.unwrap();
        assert_eq!(sender.address, "form@site.example");
        assert_eq!(sender.name.as_deref(), Some("Website help form"));
        assert_eq!(read.to[0].address, "help@acme.example");
        assert_eq!(read.reply_to.len(), 1);
        assert_eq!(read.reply_to[0].address, "kim@far.example");
        assert_eq!(read.reply_to[0].name.as_deref(), Some("Kim Lee"));
        assert_eq!(read.subject, "Installing: It stops at step 3.");
        assert_eq!(read.attachments.len(), 1);
        assert_eq!(read.attachments[0].name, "server.log");
        assert_eq!(read.attachments[0].content_type, "text/plain");
        assert_eq!(read.attachments[0].content, b"listening\n");
        assert_eq!(read.message_id.as_deref(), Some("id-1@site.example"));
        assert_eq!(read.date, Some(1_800_000_000));
        // A person's mail: it opens a ticket, which mail sent by itself does not.
        assert!(!read.automatic);
        assert!(read.has_text_part && read.html.is_some());
        assert!(
            read.text
                .starts_with("It stops at step 3.\nPort 443 is in use."),
            "{}",
            read.text
        );
        assert!(
            read.text
                .contains("Asked through the website by Kim Lee <kim@far.example>."),
            "{}",
            read.text
        );
        assert!(read.text.contains("Server version: 0.4.0"), "{}", read.text);
    }

    #[test]
    fn the_subject_is_what_it_is_about_and_how_it_begins() {
        let mut question = question();
        question.file = None;
        question.about = About::Other;
        question.message = format!("\n  {}\nmore", "word ".repeat(30));
        let subject = subject(&question);
        assert!(subject.starts_with("A question: word word"), "{subject}");
        assert!(subject.ends_with('…'), "{subject}");
        assert_eq!(
            subject.chars().count(),
            "A question: ".len() + MAX_SUBJECT_WORDS + 1
        );
        let raw = compose(
            &question,
            &Named {
                name: None,
                address: "form@site.example".into(),
            },
            &EmailAddress::parse("help@acme.example").unwrap(),
            "id-2",
            1_800_000_000,
        )
        .unwrap();
        let read = scribant_smtp::message::read(&raw).unwrap();
        assert_eq!(read.subject, subject);
        assert!(read.attachments.is_empty());
    }

    #[test]
    fn the_settings_are_checked_when_the_mailer_is_made() {
        let config = |to: &str, from: &str| MailConfig {
            to: to.into(),
            from: from.into(),
            from_name: from_name(),
            host: Some("localhost".into()),
            port: 25,
            dkim: None,
            nameservers: vec!["127.0.0.1:53".parse().unwrap()],
        };
        assert!(matches!(
            Mailer::new(&config("help", "form@site.example")),
            Err(SetupError::Address(a)) if a == "help"
        ));
        let mut unsigned = config("help@acme.example", "form@site.example");
        assert!(!Mailer::new(&unsigned).unwrap().signs());
        unsigned.dkim = Some(DkimConfig {
            selector: "form".into(),
            key: "/nowhere/key.pem".into(),
        });
        assert!(matches!(
            Mailer::new(&unsigned),
            Err(SetupError::Key { .. })
        ));
    }
}
