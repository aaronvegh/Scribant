//! Releases: the signed feed a server learns of new versions from (spec 6.9, decision 0189).
//!
//! The feed is a small JSON file with a signature beside it, made with the key that signs the
//! images (`deploy/cosign.pub`). Each release names its version, what changed, and its images
//! by digest, so an upgrade pulls exactly what the feed's signer named.
//!
//! The server fetches the feed when it starts and a few times a day, with a plain `GET` that
//! says nothing about the instance. What it reads is kept in memory, for the console and
//! `scribant admin version` to show. `scribant upgrade`, on the server's machine, reads the feed
//! the same way, from the address or from a file.

use std::fmt;
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::Context as _;
use base64::Engine as _;
use http_body_util::{BodyExt as _, Empty, Limited};
use hyper::body::Bytes;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::pkcs8::DecodePublicKey as _;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// Where our releases are published.
pub const OUR_FEED: &str = "https://scribant.app/releases.json";

/// The key our releases are signed with: the one that signs the images.
pub const OUR_KEY: &str = include_str!("../../../deploy/cosign.pub");

/// The feed's format this build reads.
const FORMAT: u32 = 1;

/// The most a feed may be: a few hundred releases of a few lines each.
pub const MAX_FEED: usize = 256 * 1024;

/// The most a signature's file may be: a P-256 signature in base64 is under a hundred bytes.
const MAX_SIGNATURE: usize = 1024;

const MAX_RELEASES: usize = 500;
const MAX_CHANGES: usize = 50;
const MAX_LINE: usize = 500;

/// How often a running server looks at the feed.
const EVERY: Duration = Duration::from_hours(6);

/// How long the feed and its signature may take to arrive.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// A version: three numbers, as `1.4.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// Changes that need care to upgrade across.
    pub major: u32,
    /// New things.
    pub minor: u32,
    /// Fixes.
    pub patch: u32,
}

impl Version {
    /// This build's version.
    #[must_use]
    pub fn current() -> Self {
        // The workspace's version is three numbers; a build whose is not is older than any.
        env!("CARGO_PKG_VERSION").parse().unwrap_or(Self {
            major: 0,
            minor: 0,
            patch: 0,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl FromStr for Version {
    type Err = FeedError;

    fn from_str(text: &str) -> Result<Self, FeedError> {
        let bad = || FeedError::Invalid(format!("{text:?} is not a version, as 1.4.0"));
        let mut parts = text.split('.');
        let mut number = || -> Result<u32, FeedError> {
            let part = parts.next().ok_or_else(bad)?;
            // Digits alone: no sign, no space, and no number too long to be one.
            if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            part.parse().map_err(|_| bad())
        };
        let version = Self {
            major: number()?,
            minor: number()?,
            patch: number()?,
        };
        if parts.next().is_some() {
            return Err(bad());
        }
        Ok(version)
    }
}

impl Serialize for Version {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// One release, as the feed describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Its version.
    pub version: Version,
    /// The day it was published, as `2026-12-23`.
    pub published: String,
    /// What it is, in a line.
    pub summary: String,
    /// What changed, a line each.
    #[serde(default)]
    pub changes: Vec<String>,
    /// Where its notes are, in full.
    #[serde(default)]
    pub notes: Option<String>,
    /// The oldest version of the Mac and iPhone apps that works with it, if it says: every
    /// part of a release has the one version (decision 0191).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apps: Option<Version>,
    /// The server's image, by digest: `ghcr.io/…/scribant-server@sha256:…`.
    pub server: String,
    /// The preview converter's image, by digest.
    pub converter: String,
}

/// The feed's format, read before the rest.
#[derive(Deserialize)]
struct Head {
    format: u32,
}

#[derive(Deserialize)]
struct Feed {
    format: u32,
    releases: Vec<Release>,
}

/// Why a feed was not read.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FeedError {
    /// The key to check it with is not a P-256 public key in PEM.
    #[error("the releases key is not a P-256 public key in PEM")]
    Key,
    /// The signature is not the key's signature of the feed.
    #[error("the feed's signature is not ours: it was not read")]
    Signature,
    /// It is larger than a feed may be.
    #[error("the feed is larger than a feed may be")]
    TooLarge,
    /// A later format, which this build does not read.
    #[error(
        "the feed is in a format newer than this version reads: upgrade by hand, as the documentation says"
    )]
    Format,
    /// It is signed, but not a feed.
    #[error("the feed cannot be read: {0}")]
    Invalid(String),
}

/// An image named by its digest, and nothing a shell or a Compose file would read otherwise.
fn check_image(what: &str, image: &str) -> Result<(), FeedError> {
    let bad = || {
        FeedError::Invalid(format!(
            "{what}: {image:?} is not an image named by its digest"
        ))
    };
    let (name, digest) = image.split_once("@sha256:").ok_or_else(bad)?;
    let name_ok = !name.is_empty()
        && name.len() <= 200
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'.' | b'-' | b'_' | b'/' | b':')
        });
    let digest_ok = digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if name_ok && digest_ok {
        Ok(())
    } else {
        Err(bad())
    }
}

/// A line a person reads: not empty, not long, and nothing a terminal would act on.
fn check_line(what: &str, line: &str) -> Result<(), FeedError> {
    if line.is_empty() || line.len() > MAX_LINE || line.chars().any(char::is_control) {
        return Err(FeedError::Invalid(format!(
            "{what} must be a line of at most {MAX_LINE} bytes"
        )));
    }
    Ok(())
}

fn check(release: &Release) -> Result<(), FeedError> {
    let version = release.version;
    check_line(&format!("{version}'s summary"), &release.summary)?;
    let day = release.published.as_bytes();
    let day_ok = day.len() == 10
        && day.iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !day_ok {
        return Err(FeedError::Invalid(format!(
            "{version}'s day, {:?}, is not a day as 2026-12-23",
            release.published
        )));
    }
    if release.changes.len() > MAX_CHANGES {
        return Err(FeedError::Invalid(format!(
            "{version} lists more than {MAX_CHANGES} changes"
        )));
    }
    for change in &release.changes {
        check_line(&format!("a change of {version}"), change)?;
    }
    if let Some(notes) = &release.notes {
        check_line(&format!("{version}'s notes"), notes)?;
        if !notes.starts_with("https://") || notes.contains(char::is_whitespace) {
            return Err(FeedError::Invalid(format!(
                "{version}'s notes must be an https:// address"
            )));
        }
    }
    check_image(&format!("{version}'s server"), &release.server)?;
    check_image(&format!("{version}'s converter"), &release.converter)
}

/// Reads a feed: checks that `signature` is `key_pem`'s signature of `feed`, then what the
/// feed says. The releases come back newest first.
///
/// `signature` is what `cosign sign-blob` writes: the signature's DER in base64, of the
/// feed's SHA-256.
///
/// # Errors
/// If the signature is not the key's, or the feed is not one this build reads. Nothing of an
/// unsigned feed is read at all.
pub fn read(feed: &[u8], signature: &[u8], key_pem: &str) -> Result<Vec<Release>, FeedError> {
    if feed.len() > MAX_FEED || signature.len() > MAX_SIGNATURE {
        return Err(FeedError::TooLarge);
    }
    let key = VerifyingKey::from_public_key_pem(key_pem.trim()).map_err(|_| FeedError::Key)?;
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(|text| {
            base64::engine::general_purpose::STANDARD
                .decode(text.trim())
                .ok()
        })
        .and_then(|der| Signature::from_der(&der).ok())
        .ok_or(FeedError::Signature)?;
    key.verify(feed, &signature)
        .map_err(|_| FeedError::Signature)?;

    parse(feed)
}

/// What a feed says, once its signature is known to be ours: the releases, newest first, each
/// within the feed's rules.
pub(crate) fn parse(feed: &[u8]) -> Result<Vec<Release>, FeedError> {
    if feed.len() > MAX_FEED {
        return Err(FeedError::TooLarge);
    }
    // The format first, alone: a later format may hold releases this build cannot read.
    let head: Head = serde_json::from_slice(feed).map_err(|e| FeedError::Invalid(e.to_string()))?;
    if head.format != FORMAT {
        return Err(FeedError::Format);
    }
    let feed: Feed = serde_json::from_slice(feed).map_err(|e| FeedError::Invalid(e.to_string()))?;
    debug_assert_eq!(feed.format, FORMAT);
    if feed.releases.len() > MAX_RELEASES {
        return Err(FeedError::Invalid(format!(
            "more than {MAX_RELEASES} releases"
        )));
    }
    let mut releases = feed.releases;
    for release in &releases {
        check(release)?;
    }
    releases.sort_by_key(|release| std::cmp::Reverse(release.version));
    if releases
        .windows(2)
        .any(|pair| pair[0].version == pair[1].version)
    {
        return Err(FeedError::Invalid("a version is listed twice".to_owned()));
    }
    Ok(releases)
}

/// The newest release after `than`, if there is one.
#[must_use]
pub fn newer<'a>(releases: &'a [Release], than: &Version) -> Option<&'a Release> {
    releases
        .iter()
        .max_by_key(|release| release.version)
        .filter(|release| release.version > *than)
}

/// The key a feed is checked with: ours, or the one in `key_file`.
///
/// # Errors
/// If `key_file` cannot be read.
pub fn key(key_file: Option<&Path>) -> anyhow::Result<String> {
    match key_file {
        Some(path) => {
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
        }
        None => Ok(OUR_KEY.to_owned()),
    }
}

/// Fetches a feed and its signature, which is at the feed's address with `.sig` after it.
/// Nothing is sent but the two requests.
///
/// # Errors
/// If either cannot be fetched whole and in time.
pub async fn fetch(feed: &str) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
    let connector = crate::https::connector(crate::https::client_config(None)?, true);
    let client: Client<_, Empty<Bytes>> = Client::builder(TokioExecutor::new()).build(connector);
    let get = |address: String, limit: usize| {
        let client = client.clone();
        async move {
            let request = http::Request::get(&address)
                .header(http::header::ACCEPT, "application/json, */*")
                .body(Empty::new())
                .with_context(|| format!("{address} is not an address"))?;
            let response = client
                .request(request)
                .await
                .with_context(|| format!("fetching {address}"))?;
            anyhow::ensure!(
                response.status().is_success(),
                "fetching {address}: {}",
                response.status()
            );
            let body = Limited::new(response.into_body(), limit)
                .collect()
                .await
                .map_err(|e| anyhow::anyhow!("reading {address}: {e}"))?;
            Ok::<_, anyhow::Error>(body.to_bytes().to_vec())
        }
    };
    tokio::time::timeout(FETCH_TIMEOUT, async {
        let body = get(feed.to_owned(), MAX_FEED).await?;
        let signature = get(format!("{feed}.sig"), MAX_SIGNATURE).await?;
        Ok((body, signature))
    })
    .await
    .map_err(|_| anyhow::anyhow!("fetching {feed}: no answer in time"))?
}

/// What a running server knows of the feed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// The newest release after this build, if the feed has one.
    pub waiting: Option<Release>,
    /// When the feed was last read, whether or not it had anything new.
    pub read_at: Option<time::OffsetDateTime>,
}

/// The server's view of the feed, shared with whoever is asked for it.
#[derive(Debug, Clone, Default)]
pub struct Watch(Arc<RwLock<Known>>);

impl Watch {
    /// What is known now.
    #[must_use]
    pub fn known(&self) -> Known {
        self.0.read().map(|known| known.clone()).unwrap_or_default()
    }

    fn set(&self, known: Known) {
        if let Ok(mut held) = self.0.write() {
            *held = known;
        }
    }

    /// Reads the feed once, and keeps what it says.
    async fn look(&self, feed: &str, key_pem: &str) {
        let read = async {
            let (body, signature) = fetch(feed).await?;
            Ok::<_, anyhow::Error>(read(&body, &signature, key_pem)?)
        };
        match read.await {
            Ok(releases) => {
                let waiting = newer(&releases, &Version::current()).cloned();
                if let Some(release) = &waiting {
                    tracing::info!(version = %release.version, "a new release is waiting");
                }
                self.set(Known {
                    waiting,
                    read_at: Some(time::OffsetDateTime::now_utc()),
                });
            }
            // What was known stays: a feed that cannot be read today says nothing new.
            Err(error) => tracing::warn!(%error, feed, "the releases feed was not read"),
        }
    }

    /// Reads the feed a while after the server starts and every few hours, until it stops.
    /// Not at once: a server that is restarting, perhaps with many others after a release, has
    /// no need of the feed in its first moments.
    pub async fn run(
        self,
        feed: String,
        key_pem: String,
        first_after: Duration,
        mut stopping: watch::Receiver<bool>,
    ) {
        tokio::select! {
            _ = stopping.wait_for(|stop| *stop) => return,
            () = tokio::time::sleep(first_after) => {}
        }
        loop {
            self.look(&feed, &key_pem).await;
            tokio::select! {
                _ = stopping.wait_for(|stop| *stop) => return,
                () = tokio::time::sleep(EVERY) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::Signer as _;
    use p256::pkcs8::EncodePublicKey as _;

    use super::*;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// A key of the test's own, and its public half as PEM.
    fn a_key(seed: u8) -> (SigningKey, String) {
        let key = SigningKey::from_slice(&[seed; 32]).unwrap();
        let pem = key
            .verifying_key()
            .to_public_key_pem(p256::pkcs8::LineEnding::LF)
            .unwrap();
        (key, pem)
    }

    /// What `cosign sign-blob` writes for `feed`.
    fn sign(key: &SigningKey, feed: &[u8]) -> Vec<u8> {
        let signature: Signature = key.sign(feed);
        base64::engine::general_purpose::STANDARD
            .encode(signature.to_der().as_bytes())
            .into_bytes()
    }

    #[test]
    fn the_feed_the_release_scripts_write_is_read() {
        // scripts/release/release.test.mjs checks that feed.mjs writes these very bytes.
        let feed = include_bytes!("../../../scripts/release/testdata/releases.json");
        let releases = parse(feed).unwrap();
        let versions: Vec<String> = releases.iter().map(|r| r.version.to_string()).collect();
        assert_eq!(versions, ["0.4.1", "0.4.0"]);
        assert_eq!(releases[0].apps, None);
        assert_eq!(releases[1].apps, Some("0.3.0".parse().unwrap()));
        assert_eq!(
            releases[1].notes.as_deref(),
            Some("https://scribant.app/releases/0.4.0")
        );
        assert_eq!(releases[1].changes.len(), 3);
        let newest = newer(&releases, &"0.4.0".parse().unwrap()).unwrap();
        assert_eq!(newest.version.to_string(), "0.4.1");
        // What the apps need is a version or nothing.
        let mut bad: serde_json::Value = serde_json::from_slice(feed).unwrap();
        bad["releases"][1]["apps"] = "soon".into();
        assert!(parse(&serde_json::to_vec(&bad).unwrap()).is_err());
    }

    fn release(version: &str) -> serde_json::Value {
        serde_json::json!({
            "version": version,
            "published": "2026-12-23",
            "summary": "Upgrades with one command.",
            "changes": ["The server says when a release is waiting.", "A new field, later."],
            "notes": format!("https://scribant.app/releases/{version}"),
            "server": format!("ghcr.io/aaronvegh/scribant-server@sha256:{DIGEST}"),
            "converter": format!("ghcr.io/aaronvegh/scribant-converter@sha256:{DIGEST}"),
            "added_later": true,
        })
    }

    fn feed(releases: &[serde_json::Value]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "format": 1, "releases": releases })).unwrap()
    }

    #[test]
    fn a_signed_feed_is_read_newest_first_and_fields_added_later_are_passed_over() {
        let (key, pem) = a_key(7);
        let body = feed(&[release("0.4.2"), release("1.10.0"), release("1.9.3")]);
        let releases = read(&body, &sign(&key, &body), &pem).unwrap();
        let versions: Vec<String> = releases.iter().map(|r| r.version.to_string()).collect();
        assert_eq!(versions, ["1.10.0", "1.9.3", "0.4.2"]);
        assert_eq!(releases[0].changes.len(), 2);
        assert_eq!(
            newer(&releases, &"1.9.3".parse().unwrap())
                .unwrap()
                .version
                .to_string(),
            "1.10.0"
        );
        assert_eq!(newer(&releases, &"1.10.0".parse().unwrap()), None);
        assert_eq!(newer(&releases, &"2.0.0".parse().unwrap()), None);
    }

    #[test]
    fn nothing_is_read_of_a_feed_that_is_not_signed_by_the_key() {
        let (key, pem) = a_key(7);
        let (other, _) = a_key(8);
        let body = feed(&[release("1.0.0")]);
        // Another's signature, a signature of other words, and none at all.
        assert_eq!(
            read(&body, &sign(&other, &body), &pem),
            Err(FeedError::Signature)
        );
        let mut changed = body.clone();
        changed.push(b' ');
        assert_eq!(
            read(&changed, &sign(&key, &body), &pem),
            Err(FeedError::Signature)
        );
        assert_eq!(read(&body, b"", &pem), Err(FeedError::Signature));
        assert_eq!(read(&body, b"not base64!", &pem), Err(FeedError::Signature));
        assert_eq!(
            read(&body, &sign(&key, &body), "not a key"),
            Err(FeedError::Key)
        );
        // Not even that it is not JSON.
        assert_eq!(
            read(b"{", &sign(&other, b"{"), &pem),
            Err(FeedError::Signature)
        );
    }

    #[test]
    fn our_own_key_is_one_a_feed_can_be_checked_with() {
        let (other, _) = a_key(9);
        let body = feed(&[]);
        assert_eq!(
            read(&body, &sign(&other, &body), OUR_KEY),
            Err(FeedError::Signature)
        );
    }

    #[test]
    fn a_signed_feed_that_is_not_a_feed_is_refused() {
        let (key, pem) = a_key(7);
        let refused = |body: Vec<u8>| read(&body, &sign(&key, &body), &pem).unwrap_err();
        assert_eq!(
            refused(
                serde_json::to_vec(&serde_json::json!({ "format": 2, "releases": "new" })).unwrap()
            ),
            FeedError::Format
        );
        assert!(matches!(refused(b"[]".to_vec()), FeedError::Invalid(_)));
        assert!(matches!(
            refused(feed(&[release("1.0.0"), release("1.0.0")])),
            FeedError::Invalid(_)
        ));
        for (field, value) in [
            ("version", serde_json::json!("1.0")),
            ("version", serde_json::json!("1.0.0-rc1")),
            ("version", serde_json::json!("1.+2.3")),
            ("version", serde_json::json!("1.2.99999999999")),
            ("published", serde_json::json!("yesterday")),
            ("summary", serde_json::json!("")),
            ("summary", serde_json::json!("x\u{1b}[2J")),
            ("summary", serde_json::json!("x".repeat(501))),
            ("changes", serde_json::json!(vec!["x"; 51])),
            ("notes", serde_json::json!("http://scribant.app/notes")),
            (
                "server",
                serde_json::json!("ghcr.io/aaronvegh/scribant-server:main"),
            ),
            (
                "server",
                serde_json::json!(format!("ghcr.io/x@sha256:{}", &DIGEST[1..])),
            ),
            (
                "converter",
                serde_json::json!(format!("x; rm -rf /@sha256:{DIGEST}")),
            ),
            (
                "converter",
                serde_json::json!(format!("$(x)@sha256:{DIGEST}")),
            ),
        ] {
            let mut one = release("1.0.0");
            one[field] = value.clone();
            assert!(
                matches!(refused(feed(&[one])), FeedError::Invalid(_)),
                "{field} = {value}"
            );
        }
        let large = vec![b' '; MAX_FEED + 1];
        assert_eq!(
            read(&large, &sign(&key, &large), &pem),
            Err(FeedError::TooLarge)
        );
    }

    #[test]
    fn versions_are_three_numbers_and_ordered_as_numbers() {
        let version = |text: &str| text.parse::<Version>().unwrap();
        assert!(version("1.10.0") > version("1.9.9"));
        assert!(version("2.0.0") > version("1.99.99"));
        assert_eq!(version("0.2.0").to_string(), "0.2.0");
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
        for bad in [
            "", "1", "1.2", "1.2.3.4", "v1.2.3", "1.2.x", " 1.2.3", "1..3", "-1.2.3",
        ] {
            assert!(bad.parse::<Version>().is_err(), "{bad:?}");
        }
    }
}
