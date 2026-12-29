//! Any bytes, as the help form's post (decision 0194): the first line is the post's
//! `Content-Type` and its token, and the rest is its body. Reading it gives a question or
//! a reason, never a panic. A question is within its limits, with nothing in its one-line
//! fields that could break a mail header, and its file, if it has one, has a name made
//! safe; it is written as mail that reads back. The token, which anyone may have written,
//! reads as a token or as nothing.
#![no_main]

use scribant_help::question::{self, Form, MAX_FILE, MAX_MESSAGE, MAX_NAME, MAX_VERSION, MIN_MESSAGE};
use scribant_help::{mail, token};
use scribant_smtp::compose::Named;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let (first, body) = match data.iter().position(|b| *b == b'\n') {
        Some(at) => (&data[..at], &data[at + 1..]),
        None => (data, &[][..]),
    };
    let Ok(first) = std::str::from_utf8(first) else {
        return;
    };
    let _ = token::read(first);
    let Some(boundary) = question::boundary(first) else {
        return;
    };
    let Ok(Form::Asked(question)) = question::read(boundary, body) else {
        return;
    };
    let one_line = |text: &str, max: usize| {
        assert!(text.chars().count() <= max, "{text:?}");
        assert!(!text.contains(|c: char| c.is_control()), "{text:?}");
    };
    assert!(!question.name.is_empty());
    one_line(&question.name, MAX_NAME);
    one_line(question.version.as_deref().unwrap_or_default(), MAX_VERSION);
    let length = question.message.chars().count();
    assert!((MIN_MESSAGE..=MAX_MESSAGE).contains(&length));
    assert!(!question.message.contains(|c: char| c.is_control() && c != '\n' && c != '\t'));
    if let Some(file) = &question.file {
        assert!(!file.content.is_empty() && file.content.len() <= MAX_FILE);
        assert!(file.name.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)), "{}", file.name);
        assert_eq!(file.name.matches('.').count(), 1, "{}", file.name);
    }
    let from = Named { name: None, address: "form@site.example".into() };
    let to = scribant_model::EmailAddress::parse("help@acme.example").expect("an address");
    let raw = mail::compose(&question, &from, &to, "id", 1_800_000_000).expect("mail is written");
    let read = scribant_smtp::message::read(&raw).expect("mail reads back");
    assert_eq!(read.reply_to.len(), 1);
    assert_eq!(read.reply_to[0].address, question.email.as_str());
    assert_eq!(read.from.expect("a sender").address, "form@site.example");
    assert_eq!(read.attachments.len(), usize::from(question.file.is_some()));
});
