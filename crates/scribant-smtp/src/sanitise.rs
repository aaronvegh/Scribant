//! HTML from outside, made safe to show (spec 6.8, decision 0098).
//!
//! `ammonia` keeps an allowlist of tags and attributes and drops everything else: scripts,
//! styles sheets, forms, frames, embeds, event attributes. On top of its defaults:
//!
//! - links may go to `http`, `https` and `mailto` only, and open nothing of the sender's;
//! - inline styles keep text and layout properties only, none of which can load anything;
//! - a remote image's `src` becomes `coldline-remote:` and its address, which loads nothing:
//!   the reader asks for it, and the server fetches it. Only `https` images of at most
//!   [`MAX_REMOTE_URL`] bytes, and the first [`MAX_REMOTE_IMAGES`] of them, are kept so; the
//!   server would fetch no other, so any other loses its `src`;
//! - an inline image named by `cid:` becomes `coldline-attachment:` and its place in the item's
//!   attachments; one naming no attachment is dropped.
//!
//! The remote images and the links found are given back, for the image proxy's check and the
//! spam rules.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// The scheme a remote image's address is kept under.
pub const REMOTE_SCHEME: &str = "coldline-remote:";

/// The longest remote image address kept, in bytes.
pub const MAX_REMOTE_URL: usize = 2048;

/// The most remote images kept, each counted once.
pub const MAX_REMOTE_IMAGES: usize = 200;

/// The scheme an inline image's attachment is named by.
pub const ATTACHMENT_SCHEME: &str = "coldline-attachment:";

/// Style properties kept: text and layout. None takes a `url()` (no `background`,
/// `background-image`, `list-style`, `border-image`, `content` or `cursor`), so a style cannot
/// load anything.
const STYLE_PROPERTIES: &[&str] = &[
    "background-color",
    "border",
    "border-bottom",
    "border-collapse",
    "border-color",
    "border-left",
    "border-radius",
    "border-right",
    "border-spacing",
    "border-style",
    "border-top",
    "border-width",
    "color",
    "direction",
    "display",
    "float",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-variant",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "list-style-type",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-height",
    "max-width",
    "min-height",
    "min-width",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "table-layout",
    "text-align",
    "text-decoration",
    "text-indent",
    "text-transform",
    "vertical-align",
    "white-space",
    "width",
    "word-break",
    "word-spacing",
];

/// Tags kept besides ammonia's defaults: what old mail still uses for layout.
const EXTRA_TAGS: &[&str] = &["center", "font"];

/// Attributes kept on any tag besides ammonia's defaults: layout, and inline styles.
const EXTRA_ATTRIBUTES: &[&str] = &[
    "align",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "color",
    "dir",
    "face",
    "height",
    "size",
    "style",
    "valign",
    "width",
];

/// What sanitising made and found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sanitised {
    /// The safe HTML.
    pub html: String,
    /// The remote images' addresses, in the order they appear, each once.
    pub remote_images: Vec<String>,
    /// The links' addresses, in the order they appear.
    pub links: Vec<String>,
}

/// What the attribute filter collects as it goes.
#[derive(Default)]
struct Found {
    remote_images: Vec<String>,
    remote_seen: HashSet<String>,
    links: Vec<String>,
}

/// Sanitises `html`. `attachments` pairs each inline image's Content-ID, without its angle
/// brackets, with its place in the item's attachments.
#[must_use]
pub fn sanitise(html: &str, attachments: &[(String, usize)]) -> Sanitised {
    let found = Arc::new(Mutex::new(Found::default()));
    let filter_found = Arc::clone(&found);
    let attachments: HashMap<String, usize> = attachments.iter().cloned().collect();
    let mut builder = ammonia::Builder::default();
    builder
        .add_tags(EXTRA_TAGS)
        .add_generic_attributes(EXTRA_ATTRIBUTES)
        .url_schemes(HashSet::from(["http", "https", "mailto", "cid"]))
        // A relative address means nothing in mail, and would resolve against Scribant.
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer nofollow"))
        .filter_style_properties(STYLE_PROPERTIES.iter().copied().collect())
        .attribute_filter(move |element, attribute, value| {
            let mut found = filter_found.lock().unwrap_or_else(PoisonError::into_inner);
            match (element, attribute) {
                ("img", "src") => image_source(value, &attachments, &mut found),
                ("a", "href") => {
                    found.links.push(value.to_owned());
                    // `cid:` is for images alone.
                    (!has_scheme(value, "cid:")).then_some(Cow::Borrowed(value))
                }
                (_, "src" | "href") if has_scheme(value, "cid:") => None,
                _ => Some(Cow::Borrowed(value)),
            }
        });
    let html = builder.clean(html).to_string();
    let found = std::mem::take(&mut *found.lock().unwrap_or_else(PoisonError::into_inner));
    Sanitised {
        html,
        remote_images: found.remote_images,
        links: found.links,
    }
}

fn has_scheme(value: &str, scheme: &str) -> bool {
    value
        .get(..scheme.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
}

fn image_source<'a>(
    value: &'a str,
    attachments: &HashMap<String, usize>,
    found: &mut Found,
) -> Option<Cow<'a, str>> {
    if has_scheme(value, "cid:") {
        let id = value[4..]
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>');
        let place = attachments.get(id)?;
        return Some(Cow::Owned(format!("{ATTACHMENT_SCHEME}{place}")));
    }
    if !has_scheme(value, "https:") || value.len() > MAX_REMOTE_URL {
        // Plain http is never fetched, and a mailto: image is nonsense.
        return None;
    }
    if !found.remote_seen.contains(value) {
        if found.remote_images.len() == MAX_REMOTE_IMAGES {
            return None;
        }
        found.remote_seen.insert(value.to_owned());
        found.remote_images.push(value.to_owned());
    }
    Some(Cow::Owned(format!("{REMOTE_SCHEME}{value}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(html: &str) -> Sanitised {
        sanitise(html, &[("logo@acme".to_owned(), 2)])
    }

    #[test]
    fn scripts_handlers_frames_and_forms_are_removed() {
        let out = clean(
            r#"<p onclick="steal()">Hi<script>steal()</script></p><iframe src="https://x.example"></iframe><form action="https://x.example"><input name="password"></form><style>p{color:red}</style><object data="x"></object>"#,
        );
        assert_eq!(out.html, "<p>Hi</p>");
    }

    /// RUSTSEC-2026-0756: a style nested deeper than the parser goes once made it panic.
    #[test]
    fn a_style_nested_without_end_is_only_dropped() {
        for open in ["(", "[", "{", "a("] {
            let style = format!("color:{}", open.repeat(5000));
            let out = clean(&format!(r#"<p style="{style}">Hi</p>"#));
            assert!(out.html.ends_with(">Hi</p>"), "{}", out.html);
            assert!(!out.html.contains(&open.repeat(2)), "{}", out.html);
        }
    }

    #[test]
    fn links_are_kept_to_safe_schemes_and_open_nothing_of_the_senders() {
        let out = clean(
            r#"<a href="https://acme.example/a">a</a><a href="javascript:steal()">b</a><a href="mailto:x@acme.example">c</a><a href="/relative">d</a><a href="cid:logo@acme">e</a>"#,
        );
        assert_eq!(
            out.html,
            r#"<a href="https://acme.example/a" rel="noopener noreferrer nofollow">a</a><a rel="noopener noreferrer nofollow">b</a><a href="mailto:x@acme.example" rel="noopener noreferrer nofollow">c</a><a rel="noopener noreferrer nofollow">d</a><a rel="noopener noreferrer nofollow">e</a>"#
        );
        assert_eq!(
            out.links,
            [
                "https://acme.example/a",
                "mailto:x@acme.example",
                "cid:logo@acme"
            ]
        );
    }

    #[test]
    fn remote_images_load_nothing_until_asked_for() {
        let out = clean(
            r#"<img src="https://tracker.example/p.gif?u=1" alt="x"><img src="https://tracker.example/p.gif?u=1"><img src="http://plain.example/i.png">"#,
        );
        assert_eq!(
            out.html,
            r#"<img src="coldline-remote:https://tracker.example/p.gif?u=1" alt="x"><img src="coldline-remote:https://tracker.example/p.gif?u=1"><img>"#
        );
        assert_eq!(out.remote_images, ["https://tracker.example/p.gif?u=1"]);
    }

    #[test]
    fn remote_images_are_kept_within_limits() {
        use std::fmt::Write as _;

        let long = format!("https://x.example/{}", "a".repeat(MAX_REMOTE_URL));
        let mut many = String::new();
        for n in 0..=MAX_REMOTE_IMAGES {
            write!(many, r#"<img src="https://x.example/{n}.png">"#).unwrap();
        }
        let out = clean(&format!(
            r#"<img src="{long}">{many}<img src="https://x.example/0.png">"#
        ));
        assert_eq!(out.remote_images.len(), MAX_REMOTE_IMAGES);
        assert!(out.remote_images.iter().all(|u| u.len() <= MAX_REMOTE_URL));
        assert!(
            !out.html
                .contains(&format!("x.example/{MAX_REMOTE_IMAGES}.png"))
        );
        assert!(
            out.html
                .ends_with(r#"<img src="coldline-remote:https://x.example/0.png">"#)
        );
    }

    #[test]
    fn inline_images_name_their_attachment() {
        let out =
            clean(r#"<img src="cid:logo@acme"><img src="CID:<logo@acme>"><img src="cid:missing">"#);
        assert_eq!(
            out.html,
            r#"<img src="coldline-attachment:2"><img src="coldline-attachment:2"><img>"#
        );
        assert!(out.remote_images.is_empty());
    }

    #[test]
    fn styles_keep_only_what_cannot_load_anything() {
        let out = clean(
            r#"<p style="color: red; background: url(https://x.example/a.png); background-image: url(x); font-weight: bold; position: fixed">x</p>"#,
        );
        assert_eq!(out.html, r#"<p style="color:red;font-weight:bold">x</p>"#);
    }

    #[test]
    fn layout_from_old_mail_is_kept() {
        let out = clean(
            r#"<table width="600" cellpadding="0" bgcolor="white"><tr><td align="center" valign="top"><font face="Arial" color="red">x</font></td></tr></table>"#,
        );
        assert_eq!(
            out.html,
            r#"<table width="600" cellpadding="0" bgcolor="white"><tbody><tr><td align="center" valign="top"><font face="Arial" color="red">x</font></td></tr></tbody></table>"#
        );
    }

    #[test]
    fn other_attributes_that_load_are_removed() {
        let out = clean(
            r#"<td background="https://x.example/bg.png">x</td><img srcset="https://x.example/a.png 2x" src="cid:logo@acme"><video src="https://x.example/v"></video>"#,
        );
        assert!(!out.html.contains("x.example"), "{}", out.html);
    }

    proptest::proptest! {
        #[test]
        fn nothing_that_loads_or_runs_survives(html in ".{0,400}") {
            let out = clean(&html);
            // Text has every `<` escaped, so each `<` left starts a tag the sanitiser kept.
            for tag in out.html.to_lowercase().split('<').skip(1) {
                let tag = tag.split('>').next().unwrap_or_default();
                proptest::prop_assert!(!tag.starts_with("script"), "{}", out.html);
                for (names, value) in attributes(tag) {
                    for name in names.split_whitespace() {
                        proptest::prop_assert!(!name.starts_with("on"), "{}", out.html);
                    }
                    let scheme: String = value
                        .chars()
                        .filter(|c| !c.is_ascii_whitespace() && !c.is_ascii_control())
                        .collect();
                    proptest::prop_assert!(!scheme.starts_with("javascript:"), "{}", out.html);
                }
            }
        }
    }

    /// A kept tag's attributes as the sanitiser writes them, `name="value"`: what stands
    /// before each value (its name, after any attributes that have no value), and the value.
    /// What a browser acts on is a name and an address's scheme; the same letters inside a
    /// value are only words.
    fn attributes(tag: &str) -> Vec<(&str, &str)> {
        let mut rest = tag.split_once(' ').map_or("", |(_, rest)| rest);
        let mut found = Vec::new();
        while let Some((names, after)) = rest.split_once("=\"") {
            let (value, next) = after.split_once('"').unwrap_or((after, ""));
            found.push((names, value));
            rest = next;
        }
        found.push((rest, ""));
        found
    }

    #[test]
    fn words_that_only_look_like_scripts_are_kept() {
        // Found by fuzzing (2026-12-14): the checks above once took these for what runs.
        let out = clean(
            r#"<img src="https://1.example/javascript:" alt="read on"><a href="https://x.example/?q=javascript:x" title="go on">a</a><a href=" java&#9;script:x()">b</a><p onclick="x()">c</p>"#,
        );
        assert_eq!(
            out.html,
            r#"<img src="coldline-remote:https://1.example/javascript:" alt="read on"><a href="https://x.example/?q=javascript:x" title="go on" rel="noopener noreferrer nofollow">a</a><a rel="noopener noreferrer nofollow">b</a><p>c</p>"#
        );
    }
}
