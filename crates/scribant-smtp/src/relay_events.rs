//! A relay's delivery events (decision 0102): what Mailgun reports about mail it took from us.
//!
//! Mailgun sends mail with an envelope sender of its own, so bounces never reach the gateway;
//! most refusals happen while Mailgun is talking to the other server anyway. It reports each
//! outcome to a webhook instead, as JSON signed with the domain's webhook signing key. [`read`]
//! reads one such event, from anyone, keeping limits on everything it keeps; the server checks
//! the signature and records the outcome.

use serde::Deserialize;

/// The most of a server's words kept, in characters.
pub const MAX_WORDS: usize = 1000;

/// The longest token accepted, in octets. Mailgun's are 50.
pub const MAX_TOKEN: usize = 256;

/// The longest `Message-ID` accepted, in octets: a header line's limit.
pub const MAX_MESSAGE_ID: usize = 998;

/// What Mailgun signs: `timestamp` then `token`, with HMAC-SHA256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// When Mailgun sent it, in seconds since 1970.
    pub timestamp: i64,
    /// What the signature is over: the timestamp as Mailgun gave it, then the token.
    pub text: String,
    /// A random token, used once.
    pub token: String,
    /// The signature, as 32 octets.
    pub signature: [u8; 32],
}

/// How the delivery went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Failed for good. `hard` if the address itself was refused, or Mailgun refuses to send
    /// to it after earlier hard bounces.
    Failed {
        /// Whether the address was refused for good.
        hard: bool,
    },
    /// Failed for now: Mailgun tries again, and reports a permanent failure if it gives up.
    Deferred,
    /// Anything else, such as delivered, opened or complained: nothing to record.
    Other,
}

/// An event, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Its signature.
    pub signed: Signed,
    /// How the delivery went.
    pub outcome: Outcome,
    /// The recipient, in lower case.
    pub recipient: String,
    /// The message's `Message-ID`, without angle brackets.
    pub message_id: String,
    /// The other server's words, or else Mailgun's reason, without control characters.
    pub words: String,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "signature")]
    signed: Signature,
    #[serde(rename = "event-data")]
    event: EventData,
}

#[derive(Deserialize)]
struct Signature {
    timestamp: Timestamp,
    token: String,
    #[serde(rename = "signature")]
    hmac: String,
}

/// Mailgun gives the timestamp as a string; accept a number too.
#[derive(Deserialize)]
#[serde(untagged)]
enum Timestamp {
    Text(String),
    Number(i64),
}

#[derive(Deserialize)]
struct EventData {
    event: String,
    #[serde(default)]
    severity: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    recipient: Option<String>,
    #[serde(default)]
    message: Option<MessageData>,
    #[serde(default, rename = "delivery-status")]
    status: Option<DeliveryStatus>,
}

#[derive(Deserialize)]
struct MessageData {
    #[serde(default)]
    headers: Headers,
}

#[derive(Deserialize, Default)]
struct Headers {
    #[serde(default, rename = "message-id")]
    message_id: Option<String>,
}

#[derive(Deserialize)]
struct DeliveryStatus {
    #[serde(default)]
    code: Option<serde_json::Value>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "enhanced-code")]
    enhanced: Option<String>,
}

fn hex32(text: &str) -> Option<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let digit = |b: u8| {
        char::from(b)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    let mut out = [0u8; 32];
    for (o, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *o = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

/// Whether `word` is an enhanced status code, such as `5.1.1`.
fn is_status(word: &str) -> bool {
    let parts: Vec<&str> = word.split('.').collect();
    parts.len() == 3
        && matches!(parts[0], "2" | "4" | "5")
        && parts[1..]
            .iter()
            .all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// A server's reply as one line: a reply of several lines starts each with its status code, as
/// Gmail's do, and only the first is kept.
fn cleaned(text: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or("");
    let status = first.split(' ').next().filter(|w| is_status(w));
    let mut joined = first.to_owned();
    for line in lines {
        let line = match status {
            Some(status) => line.strip_prefix(status).map_or(line, str::trim_start),
            None => line,
        };
        joined.push(' ');
        joined.push_str(line);
    }
    let text: String = joined
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_WORDS)
        .collect();
    text.trim().to_owned()
}

/// Reads an event Mailgun posted, or `None` if it is not one: not JSON, unsigned, or missing
/// what any event has. Whether it is genuine is for the signature to say.
#[must_use]
pub fn read(body: &[u8]) -> Option<Event> {
    let payload: Payload = serde_json::from_slice(body).ok()?;
    let (timestamp, given) = match payload.signed.timestamp {
        Timestamp::Number(n) => (n, n.to_string()),
        Timestamp::Text(text) if text.len() <= 20 => (text.parse().ok()?, text),
        Timestamp::Text(_) => return None,
    };
    let token = payload.signed.token;
    if token.is_empty() || token.len() > MAX_TOKEN || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let signed = Signed {
        timestamp,
        text: format!("{given}{token}"),
        token,
        signature: hex32(&payload.signed.hmac)?,
    };
    let event = payload.event;
    let recipient = event.recipient?.trim().to_lowercase();
    if recipient.len() > 254 || !recipient.contains('@') || recipient.chars().any(char::is_control)
    {
        return None;
    }
    let message_id = event.message?.headers.message_id?;
    let message_id = message_id.trim();
    let message_id = message_id
        .strip_prefix('<')
        .and_then(|m| m.strip_suffix('>'))
        .unwrap_or(message_id);
    // A bracket left over, as from `<a@b` with no `>`, is no message id.
    if message_id.is_empty()
        || message_id.len() > MAX_MESSAGE_ID
        || !message_id.bytes().all(|b| b.is_ascii_graphic())
        || message_id.contains(['<', '>'])
    {
        return None;
    }
    let status = event.status;
    let code = status
        .as_ref()
        .and_then(|s| s.code.as_ref())
        .and_then(serde_json::Value::as_u64);
    let enhanced = status.as_ref().and_then(|s| s.enhanced.as_deref());
    let reason = event.reason.as_deref().unwrap_or("");
    let outcome = match (event.event.as_str(), event.severity.as_deref()) {
        ("failed", Some("permanent")) => Outcome::Failed {
            hard: reason == "suppress-bounce"
                || enhanced.is_some_and(|e| e.starts_with('5'))
                || (enhanced.is_none() && code.is_some_and(|c| (500..600).contains(&c))),
        },
        ("failed", _) => Outcome::Deferred,
        _ => Outcome::Other,
    };
    let words = status
        .as_ref()
        .and_then(|s| {
            [&s.message, &s.description]
                .into_iter()
                .flatten()
                .find(|w| !w.trim().is_empty())
                .cloned()
        })
        .unwrap_or_else(|| reason.to_owned());
    Some(Event {
        signed,
        outcome,
        recipient,
        message_id: message_id.to_owned(),
        words: cleaned(&words),
    })
}

/// Who a notice of a failure the relay reported is from: the name Gmail's own reports use.
pub const NOTICE_FROM: (&str, &str) = ("Mail Delivery Subsystem", "mailer-daemon@mailgun.org");

/// What a notice says, as plain text.
#[must_use]
pub fn notice_text(recipient: &str, words: &str) -> String {
    format!(
        "Your message to {recipient} could not be delivered.\n\n\
         Their server said: {words}\n\n\
         Mailgun, which sends this team's mail, reported this."
    )
}

/// A notice's subject, for a message whose subject was `subject`.
#[must_use]
pub fn notice_subject(subject: &str) -> String {
    if subject.trim().is_empty() {
        "Not delivered".to_owned()
    } else {
        format!("Not delivered: {}", subject.trim())
    }
}

/// What the checks of a notice say, as kept on its item: not the gateway's, since the relay's
/// event came signed, not as mail (decision 0102).
pub const NOTICE_CHECKS: &str = "relay=mailgun; signature=pass";

/// A notice that `event`'s message, `subject`, sent from `mailbox`, did not reach its
/// recipient: a message kept in the item's conversation, as a bounce report would be, so that
/// the sender finds it in their Inbox (decision 0102). It answers `message_id`.
///
/// # Errors
/// If writing fails, which writing to memory does not.
pub fn notice(
    event: &Event,
    mailbox: &str,
    subject: &str,
    message_id: &str,
) -> std::io::Result<Vec<u8>> {
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    };
    mail_builder::MessageBuilder::new()
        .from((NOTICE_FROM.0, NOTICE_FROM.1))
        .to(clean(mailbox))
        .subject(clean(&notice_subject(subject)))
        .date(event.signed.timestamp)
        .in_reply_to(clean(message_id))
        .references(clean(message_id))
        .header(
            "Auto-Submitted",
            mail_builder::headers::raw::Raw::new("auto-generated"),
        )
        .text_body(notice_text(&event.recipient, &event.words))
        .write_to_vec()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const SIGNATURE: &str = "d2271d12299f6592d9d44cd9d250f0704e4674c30d79d07c47a66f95ce71cf55";

    fn event(data: &serde_json::Value) -> Vec<u8> {
        serde_json::json!({
            "signature": { "timestamp": "1763700000", "token": "a8ce0edb2dd8301dee6c", "signature": SIGNATURE },
            "event-data": data,
        })
        .to_string()
        .into_bytes()
    }

    /// The event Mailgun sent for step 7's test, cut down.
    fn bounce() -> serde_json::Value {
        serde_json::json!({
            "event": "failed",
            "severity": "permanent",
            "reason": "bounce",
            "recipient": "Nobody@Gmail.com",
            "message": { "headers": { "message-id": "0195a1b2-0000-7000-8000-000000000001@scribant.example" } },
            "delivery-status": {
                "code": 550,
                "enhanced-code": "5.1.1",
                "message": "5.1.1 The email account that you tried to reach does not exist.\n",
                "description": "",
            },
        })
    }

    #[test]
    fn a_hard_bounce_is_read() {
        let read = read(&event(&bounce())).unwrap();
        assert_eq!(read.outcome, Outcome::Failed { hard: true });
        assert_eq!(read.recipient, "nobody@gmail.com");
        assert_eq!(
            read.message_id,
            "0195a1b2-0000-7000-8000-000000000001@scribant.example"
        );
        assert_eq!(
            read.words,
            "5.1.1 The email account that you tried to reach does not exist."
        );
        // A reply of several lines, as Gmail gives it, reads as one.
        let mut data = bounce();
        data["delivery-status"]["message"] = "5.1.1 The email account that you tried to reach does not exist. Please try\n5.1.1 double-checking the recipient's email address for typos or\n5.1.1 unnecessary spaces. d75a77b69 - gsmtp".into();
        assert_eq!(
            super::read(&event(&data)).unwrap().words,
            "5.1.1 The email account that you tried to reach does not exist. Please try double-checking the recipient's email address for typos or unnecessary spaces. d75a77b69 - gsmtp"
        );
        assert_eq!(read.signed.timestamp, 1_763_700_000);
        assert_eq!(read.signed.text, "1763700000a8ce0edb2dd8301dee6c");
        assert_eq!(read.signed.signature[0], 0xd2);
    }

    #[test]
    fn severity_and_reason_decide_the_outcome() {
        let mut data = bounce();
        data["severity"] = "temporary".into();
        assert_eq!(read(&event(&data)).unwrap().outcome, Outcome::Deferred);

        // Mailgun gave up after trying again: failed, but not the address's fault.
        let mut data = bounce();
        data["reason"] = "old".into();
        data["delivery-status"] = serde_json::json!({ "code": 421, "message": "try later" });
        assert_eq!(
            read(&event(&data)).unwrap().outcome,
            Outcome::Failed { hard: false }
        );

        // Not sent at all, after earlier hard bounces at Mailgun.
        let mut data = bounce();
        data["reason"] = "suppress-bounce".into();
        data["delivery-status"] = serde_json::json!({ "code": 605, "description": "Not delivering to previously bounced address" });
        let suppressed = read(&event(&data)).unwrap();
        assert_eq!(suppressed.outcome, Outcome::Failed { hard: true });
        assert_eq!(
            suppressed.words,
            "Not delivering to previously bounced address"
        );

        let mut data = bounce();
        data["event"] = "delivered".into();
        assert_eq!(read(&event(&data)).unwrap().outcome, Outcome::Other);
    }

    #[test]
    fn what_is_not_an_event_is_passed_over() {
        assert_eq!(read(b"not json"), None);
        assert_eq!(read(b"{}"), None);
        let mut data = bounce();
        data["message"] = serde_json::json!({ "headers": {} });
        assert_eq!(read(&event(&data)), None);
        let mut data = bounce();
        data["recipient"] = "nobody".into();
        assert_eq!(read(&event(&data)), None);
        let bad = String::from_utf8(event(&bounce()))
            .unwrap()
            .replace(SIGNATURE, "zz");
        assert_eq!(read(bad.as_bytes()), None);
    }

    #[test]
    fn a_notice_answers_the_message_in_its_conversation() {
        let event = read(&event(&bounce())).unwrap();
        let raw = notice(
            &event,
            "aaron@scribant.example",
            "Fail test",
            "0195a1b2-0000-7000-8000-000000000001@scribant.example",
        )
        .unwrap();
        // Read as the gateway reads mail.
        let read = crate::message::read(&raw).unwrap();
        assert_eq!(read.subject, "Not delivered: Fail test");
        assert_eq!(
            read.answers,
            ["0195a1b2-0000-7000-8000-000000000001@scribant.example"]
        );
        assert_eq!(read.from.unwrap().address, NOTICE_FROM.1);
        let text = read.text;
        assert!(
            text.contains("Your message to nobody@gmail.com could not be delivered."),
            "{text}"
        );
        assert!(text.contains("does not exist."), "{text}");
    }

    #[test]
    fn angle_brackets_and_control_characters_go() {
        let mut data = bounce();
        data["message"]["headers"]["message-id"] = "<a@b.example>".into();
        data["delivery-status"]["message"] = "one\r\ntwo\u{7}three".into();
        let read = read(&event(&data)).unwrap();
        assert_eq!(read.message_id, "a@b.example");
        assert_eq!(read.words, "one two three");
        // Brackets that do not pair are not taken off: the event is passed over (found by
        // fuzzing, 2026-12-14).
        for odd in [
            "<a@b.example",
            "a@b.example>",
            "<<a@b.example>>",
            "a<b@c.example",
        ] {
            data["message"]["headers"]["message-id"] = odd.into();
            assert!(super::read(&event(&data)).is_none(), "{odd}");
        }
    }
}
