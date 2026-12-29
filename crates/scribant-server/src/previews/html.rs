//! What a page says about itself, read from its head (decision 0055): its title, description,
//! site name and image, from Open Graph and Twitter `meta` tags, or the `title` element and the
//! `description` meta tag.
//!
//! Pages are untrusted input from anywhere, so this is a small scanner rather than an HTML
//! parser: it reads tags in order and nothing else, skips comments, scripts and styles, and stops
//! at the body or the end of the head. Every field it gives is plain text, with character
//! references decoded, white space collapsed, control characters dropped and length capped. It
//! never fails: a page it cannot read has nothing to show.

/// The longest title kept, in characters.
pub(crate) const MAX_TITLE: usize = 300;
/// The longest description kept, in characters.
pub(crate) const MAX_DESCRIPTION: usize = 1000;
/// The longest site name kept, in characters.
pub(crate) const MAX_SITE_NAME: usize = 100;
/// The longest image address kept, in bytes.
pub(crate) const MAX_IMAGE_URL: usize = 2048;

/// What a page's head says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Head {
    /// Its title.
    pub(crate) title: Option<String>,
    /// Its description.
    pub(crate) description: Option<String>,
    /// The site's name.
    pub(crate) site_name: Option<String>,
    /// Its image's address, as written: possibly relative.
    pub(crate) image: Option<String>,
}

/// Reads what `page` says about itself.
pub(crate) fn head(page: &str) -> Head {
    let mut found = Found::default();
    let mut rest = page;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix("!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        if rest.starts_with('!') || rest.starts_with('?') {
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        let closing = rest.starts_with('/');
        let name_start = usize::from(closing);
        let name_len = rest[name_start..]
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len() - name_start);
        let name = rest[name_start..name_start + name_len].to_ascii_lowercase();
        let (attributes, after) = tag_rest(&rest[name_start + name_len..]);
        rest = after;
        if closing {
            if name == "head" {
                break;
            }
            continue;
        }
        match name.as_str() {
            "body" => break,
            "meta" => found.meta(&attributes),
            "title" => {
                let (text, after) = until_closing(rest, "title");
                if found.title_tag.is_none() {
                    found.title_tag = Some(decode(text));
                }
                rest = after;
            }
            "script" | "style" | "noscript" | "template" | "textarea" => {
                rest = until_closing(rest, &name).1;
            }
            _ => {}
        }
    }
    found.into_head()
}

/// The `meta` values a page gave, and its `title` element.
#[derive(Default)]
struct Found {
    og_title: Option<String>,
    twitter_title: Option<String>,
    title_tag: Option<String>,
    og_description: Option<String>,
    twitter_description: Option<String>,
    description: Option<String>,
    site_name: Option<String>,
    og_image: Option<String>,
    twitter_image: Option<String>,
}

impl Found {
    fn meta(&mut self, attributes: &[(String, String)]) {
        let get = |key: &str| {
            attributes
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        let Some(content) = get("content") else {
            return;
        };
        let key = get("property")
            .or_else(|| get("name"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let slot = match key.as_str() {
            "og:title" => &mut self.og_title,
            "twitter:title" => &mut self.twitter_title,
            "og:description" => &mut self.og_description,
            "twitter:description" => &mut self.twitter_description,
            "description" => &mut self.description,
            "og:site_name" => &mut self.site_name,
            "og:image" | "og:image:url" | "og:image:secure_url" => &mut self.og_image,
            "twitter:image" | "twitter:image:src" => &mut self.twitter_image,
            _ => return,
        };
        if slot.is_none() {
            *slot = Some(content.to_owned());
        }
    }

    fn into_head(self) -> Head {
        let text =
            |v: Option<String>, max: usize| v.map(|v| clean(&v, max)).filter(|v| !v.is_empty());
        Head {
            title: text(
                self.og_title.or(self.twitter_title).or(self.title_tag),
                MAX_TITLE,
            ),
            description: text(
                self.og_description
                    .or(self.twitter_description)
                    .or(self.description),
                MAX_DESCRIPTION,
            ),
            site_name: text(self.site_name, MAX_SITE_NAME),
            image: self
                .og_image
                .or(self.twitter_image)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty() && v.len() <= MAX_IMAGE_URL),
        }
    }
}

/// A tag's attributes, names lower-cased and values decoded, and what follows the tag.
fn tag_rest(mut s: &str) -> (Vec<(String, String)>, &str) {
    let mut attributes = Vec::new();
    loop {
        s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if s.is_empty() {
            return (attributes, s);
        }
        if let Some(after) = s.strip_prefix('>') {
            return (attributes, after);
        }
        let name_len = s
            .find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '>' || c == '/')
            .unwrap_or(s.len())
            .max(1);
        let name = s[..name_len].to_ascii_lowercase();
        s = s[name_len..].trim_start_matches(|c: char| c.is_ascii_whitespace());
        let Some(after) = s.strip_prefix('=') else {
            attributes.push((name, String::new()));
            continue;
        };
        s = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let value;
        if let Some(quote) = s.chars().next().filter(|c| *c == '"' || *c == '\'') {
            let inner = &s[1..];
            let end = inner.find(quote).unwrap_or(inner.len());
            value = &inner[..end];
            s = inner.get(end + 1..).unwrap_or("");
        } else {
            let end = s
                .find(|c: char| c.is_ascii_whitespace() || c == '>')
                .unwrap_or(s.len());
            value = &s[..end];
            s = &s[end..];
        }
        attributes.push((name, decode(value)));
    }
}

/// The text before `</name`, matched without regard to case, and what follows that tag.
fn until_closing<'a>(s: &'a str, name: &str) -> (&'a str, &'a str) {
    let needle = format!("</{name}");
    let lower = s.to_ascii_lowercase();
    match lower.find(&needle) {
        Some(at) => {
            let after = &s[at..];
            let end = after.find('>').map_or(after.len(), |e| e + 1);
            (&s[..at], &after[end..])
        }
        None => (s, ""),
    }
}

/// Decodes character references: numeric ones, and the named ones pages use in titles.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .map_or(rest.len(), |e| e + 1);
        let name = &rest[1..end];
        let terminated = rest[end..].starts_with(';');
        if let Some(c) = reference(name) {
            out.push(c);
            rest = &rest[end + usize::from(terminated)..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn reference(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| *c != '\0');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "middot" => '·',
        "bull" => '•',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        _ => return None,
    })
}

/// Plain text: white space collapsed, control and formatting characters dropped, at most
/// `max` characters.
fn clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        // Controls, and the format characters that reorder or hide text (bidi overrides,
        // zero-width characters).
        if c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            continue;
        }
        if space {
            if count + 1 >= max {
                break;
            }
            out.push(' ');
            count += 1;
            space = false;
        }
        if count == max {
            break;
        }
        out.push(c);
        count += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_graph_comes_first_then_twitter_then_the_page_itself() {
        let page = r#"<!doctype html><html><head>
            <meta charset="utf-8">
            <title>Plain &amp; simple</title>
            <meta name="description" content="The page's own words">
            <meta name="twitter:title" content="Twitter title">
            <meta property="og:title" content="  Open
                Graph   title ">
            <meta property="og:site_name" content=Example>
            <META PROPERTY='og:image' CONTENT='/images/a.png'>
            <meta property="og:image" content="/images/second.png">
            </head><body><meta property="og:description" content="too late"></body></html>"#;
        assert_eq!(
            head(page),
            Head {
                title: Some("Open Graph title".into()),
                description: Some("The page's own words".into()),
                site_name: Some("Example".into()),
                image: Some("/images/a.png".into()),
            }
        );
        let plain = "<head><title>Just a &lt;title&gt; &#8212; &#x2014;</title></head>";
        assert_eq!(head(plain).title.as_deref(), Some("Just a <title> — —"));
    }

    #[test]
    fn comments_scripts_and_styles_hide_nothing_and_add_nothing() {
        let page = r#"<head>
            <!-- <meta property="og:title" content="in a comment"> -->
            <script>document.write('<meta property="og:title" content="in a script">')</script>
            <style>/* <title>in a style</title> */</style>
            <meta property="og:title" content="Real">
            </head>"#;
        assert_eq!(head(page).title.as_deref(), Some("Real"));
        assert_eq!(
            head("<title>Open, never closed").title.as_deref(),
            Some("Open, never closed")
        );
    }

    #[test]
    fn text_is_cleaned_and_capped() {
        let long = "x".repeat(MAX_TITLE + 50);
        let page = format!("<meta property=og:title content=\"{long}\">");
        assert_eq!(
            head(&page).title.map(|t| t.chars().count()),
            Some(MAX_TITLE)
        );
        let tricky = "<title>a\u{202e}b\u{200b}c\u{7}d &bogus; &#0; &#xFFFFFFFF;</title>";
        assert_eq!(
            head(tricky).title.as_deref(),
            Some("abcd &bogus; &#0; &#xFFFFFFFF;")
        );
        assert_eq!(head("<title>   </title>").title, None);
        assert_eq!(head("").title, None);
        assert_eq!(head("<<<>>><meta content><meta =x>").title, None);
    }
}
