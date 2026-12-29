//! Link previews in the client (spec 8.1, decision 0055).
//!
//! A link to a Scribant object, `coldline:<id>` (decision 0027), is previewed from what the user
//! may see: the copy this device holds, or else the server's answer for the user, which refuses
//! what they may not view. Nothing about it is kept beyond the object's own copy, so a preview
//! never outlives the user's access.
//!
//! An external link is previewed by the server, which fetches the page so that the user's
//! address never reaches the site. The client never fetches it. What the server gives is kept on
//! this device, in its encrypted database, for a day, and an address with nothing to show for
//! an hour. A preview's image is shown through `scribant-blob://`, by the hash of the address.

use rusqlite::{OptionalExtension as _, params};
use scribant_model::ObjectId;
use scribant_proto::scribant_capnp::link_preview;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use time::OffsetDateTime;
use ts_rs::TS;

use crate::client::Account;
use crate::error::{ClientError, Result};
use crate::outbox::to_view;
use crate::store::{LocalStore, storage};
use crate::view::{NavEntryView, ObjectView};

/// The longest link previewed, in bytes, as the server allows.
pub const MAX_LINK: usize = 2048;

/// How long a preview from the server is used, in seconds.
const FOUND_FOR: i64 = 24 * 60 * 60;
/// How long an address with nothing to show is left before the server is asked again.
const NONE_FOR: i64 = 60 * 60;

/// A link's preview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LinkPreviewView {
    /// A Scribant object the user may view.
    Object {
        /// The object, with the user's changes not yet final shown.
        object: ObjectView,
        /// The nearest place in the user's navigation it is in, such as its channel or space.
        place: Option<NavEntryView>,
    },
    /// A Scribant object that does not exist, or that the user may not view.
    Unavailable,
    /// An external page.
    #[serde(rename_all = "camelCase")]
    External {
        /// The page's address, after redirects.
        url: String,
        /// The site's name.
        site_name: Option<String>,
        /// The page's title.
        title: String,
        /// Its description.
        description: Option<String>,
        /// Its image, if it has one.
        image: Option<PreviewImage>,
    },
    /// An external page with nothing to show.
    Nothing,
    /// The org has turned external previews off.
    Off,
}

/// A preview's image, encoded again by the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreviewImage {
    /// What names it to `scribant-blob://`: the hash of the link.
    pub key: String,
    /// The original's width and height, for its shape.
    pub width: u32,
    /// Its height.
    pub height: u32,
}

/// The key a link's preview is kept by: the hex SHA-256 of the link.
fn key_of(url: &str) -> String {
    use std::fmt::Write as _;
    Sha256::digest(url.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

/// The object a `coldline:` link names, if it is one.
#[must_use]
pub fn object_link(link: &str) -> Option<ObjectId> {
    link.strip_prefix("coldline:")?.parse().ok()
}

/// An external link as the server takes it: `http` or `https`, at most [`MAX_LINK`] bytes,
/// without its fragment.
fn external_link(link: &str) -> Result<String> {
    let lower = link.get(..8).unwrap_or(link).to_ascii_lowercase();
    if link.len() > MAX_LINK || !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(ClientError::NotAllowed(format!(
            "{link:?} is not an http or https link of at most {MAX_LINK} bytes"
        )));
    }
    Ok(link.split('#').next().unwrap_or(link).to_owned())
}

impl LocalStore {
    /// The preview kept for `url`, if it is still fresh `now`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn kept_preview(&self, url: &str, now: OffsetDateTime) -> Result<Option<LinkPreviewView>> {
        let row: Option<(i64, Option<String>)> = self
            .conn
            .query_row(
                "SELECT fetched_at, preview FROM link_previews WHERE key = ?1",
                [key_of(url)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(storage)?;
        let Some((at, preview)) = row else {
            return Ok(None);
        };
        let fresh = if preview.is_some() {
            FOUND_FOR
        } else {
            NONE_FOR
        };
        if now.unix_timestamp() - at > fresh {
            return Ok(None);
        }
        Ok(Some(match preview {
            Some(json) => serde_json::from_str(&json).map_err(storage)?,
            None => LinkPreviewView::Nothing,
        }))
    }

    /// Keeps what the server gave for `url`: a preview, with its image, or nothing to show.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn keep_link_preview(
        &self,
        url: &str,
        preview: &LinkPreviewView,
        image: Option<(&[u8], &str)>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let json = match preview {
            LinkPreviewView::External { .. } => {
                Some(serde_json::to_string(preview).map_err(storage)?)
            }
            _ => None,
        };
        self.conn
            .execute(
                "INSERT INTO link_previews (key, url, fetched_at, preview, image, media_type) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT (key) DO UPDATE SET \
                 url = excluded.url, fetched_at = excluded.fetched_at, preview = excluded.preview, \
                 image = excluded.image, media_type = excluded.media_type",
                params![
                    key_of(url),
                    url,
                    now.unix_timestamp(),
                    json,
                    image.map(|(bytes, _)| bytes),
                    image.map(|(_, media)| media),
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// A kept preview's image and its media type, by its key.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn preview_image(&self, key: &str) -> Result<Option<(Vec<u8>, String)>> {
        self.conn
            .query_row(
                "SELECT image, media_type FROM link_previews WHERE key = ?1 \
                 AND image IS NOT NULL AND media_type IS NOT NULL",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(storage)
    }

    /// Forgets previews older than a day, and every one if `all`, as when the org turns
    /// previews off.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn forget_link_previews(&self, all: bool, now: OffsetDateTime) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM link_previews WHERE ?1 OR fetched_at < ?2",
                params![all, now.unix_timestamp() - FOUND_FOR],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// The nearest place in the user's navigation that holds `object`.
    fn place_of(&self, path: &[ObjectId]) -> Result<Option<NavEntryView>> {
        let Some(directory) = self.directory()? else {
            return Ok(None);
        };
        Ok(path.iter().rev().find_map(|ancestor| {
            let id = ancestor.to_string();
            directory.navigation.iter().find(|n| n.id == id).cloned()
        }))
    }
}

impl Account {
    /// The preview of a link: a `coldline:` link from what the user may see, or an `http` or
    /// `https` one from the server (decision 0055).
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the link is neither; [`ClientError::Network`] when the
    /// device is offline and has no answer kept.
    pub async fn link_preview(&self, link: &str) -> Result<LinkPreviewView> {
        if let Some(id) = object_link(link) {
            return self.object_preview(id).await;
        }
        let url = external_link(link)?;
        self.handle
            .call_async(move |shared| async move {
                let now = OffsetDateTime::now_utc();
                if let Some(kept) = shared.with_store(|s| s.kept_preview(&url, now))? {
                    return Ok(kept);
                }
                let session = shared.session_online()?;
                let previews = session
                    .previews_request()
                    .send()
                    .promise
                    .await?
                    .get()?
                    .get_previews()?;
                let mut request = previews.external_request();
                request.get().set_url(url.as_str());
                let response = request.send().promise.await?;
                let preview = response.get()?.get_preview()?;
                let protocol = |e: capnp::Error| ClientError::Protocol(e.to_string());
                match preview
                    .which()
                    .map_err(|e| ClientError::Protocol(e.to_string()))?
                {
                    link_preview::Off(()) => {
                        shared.with_store(|s| s.forget_link_previews(true, now))?;
                        Ok(LinkPreviewView::Off)
                    }
                    link_preview::None(()) => {
                        let view = LinkPreviewView::Nothing;
                        shared.with_store(|s| s.keep_link_preview(&url, &view, None, now))?;
                        Ok(view)
                    }
                    link_preview::Found(found) => {
                        let found = found?;
                        let text = |t: capnp::text::Reader<'_>| -> Result<String> {
                            t.to_string()
                                .map_err(|e| ClientError::Protocol(e.to_string()))
                        };
                        let optional = |s: String| (!s.is_empty()).then_some(s);
                        let image = found.get_image().map_err(protocol)?;
                        let media_type = text(found.get_image_type()?)?;
                        let shown = (!image.is_empty()
                            && matches!(media_type.as_str(), "image/png" | "image/jpeg"))
                        .then(|| PreviewImage {
                            key: key_of(&url),
                            width: found.get_image_width(),
                            height: found.get_image_height(),
                        });
                        let view = LinkPreviewView::External {
                            url: text(found.get_url()?)?,
                            site_name: optional(text(found.get_site_name()?)?),
                            title: text(found.get_title()?)?,
                            description: optional(text(found.get_description()?)?),
                            image: shown.clone(),
                        };
                        let image = shown.map(|_| (image, media_type.as_str()));
                        shared.with_store(|s| {
                            s.forget_link_previews(false, now)?;
                            s.keep_link_preview(&url, &view, image, now)
                        })?;
                        Ok(view)
                    }
                }
            })
            .await
    }

    /// The preview of an object: the copy held, or the server's for the user.
    async fn object_preview(&self, id: ObjectId) -> Result<LinkPreviewView> {
        let user = self.user().await?;
        self.handle
            .call_async(move |shared| async move {
                let held = shared.with_store(|s| {
                    let Some(view) = s.object_view(id, user)? else {
                        return Ok(None);
                    };
                    let path = s.object(id)?.map(|o| o.path).unwrap_or_default();
                    Ok(Some((view, s.place_of(&path)?)))
                })?;
                if let Some((object, place)) = held {
                    return Ok(LinkPreviewView::Object { object, place });
                }
                let org = shared.record()?.org;
                let objects = shared.online()?;
                let mut request = objects.get_request();
                request.get().set_id(id.as_uuid().as_bytes());
                let object = match request.send().promise.await {
                    Ok(response) => {
                        scribant_proto::convert::read_object(org, response.get()?.get_object()?)
                            .map_err(|e| ClientError::Protocol(e.to_string()))?
                    }
                    // The server says not found for what the user may not view.
                    Err(error) if error.kind == capnp::ErrorKind::Failed => {
                        return Ok(LinkPreviewView::Unavailable);
                    }
                    Err(error) => return Err(error.into()),
                };
                let place = shared.with_store(|s| s.place_of(&object.path))?;
                Ok(LinkPreviewView::Object {
                    object: to_view(&(object, false)),
                    place,
                })
            })
            .await
    }

    /// A kept preview's image and its media type, for `scribant-blob://`.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn preview_image(&self, key: &str) -> Result<Option<(Vec<u8>, String)>> {
        let key = key.to_owned();
        self.handle
            .call(move |shared| shared.with_store(|s| s.preview_image(&key)))
            .await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn links_are_told_apart_and_checked() {
        let id = ObjectId::generate();
        assert_eq!(object_link(&format!("coldline:{id}")), Some(id));
        assert_eq!(object_link("coldline:nope"), None);
        assert_eq!(object_link("https://example.com"), None);
        assert_eq!(
            external_link("HTTPS://example.com/a#b").unwrap(),
            "HTTPS://example.com/a"
        );
        assert!(external_link("ftp://example.com").is_err());
        assert!(external_link("javascript:alert(1)").is_err());
        assert!(external_link(&format!("https://e.com/{}", "a".repeat(MAX_LINK))).is_err());
        assert_eq!(key_of("x").len(), 64);
    }

    #[test]
    fn previews_are_kept_a_day_and_nothing_an_hour() {
        let folder = crate::store::tests::temp_folder();
        let store = LocalStore::open(&folder, &crate::secrets::Secret::random().unwrap()).unwrap();
        let now = OffsetDateTime::now_utc();
        let url = "https://example.com/post";
        let found = LinkPreviewView::External {
            url: url.into(),
            site_name: Some("Example".into()),
            title: "A post".into(),
            description: None,
            image: Some(PreviewImage {
                key: key_of(url),
                width: 40,
                height: 20,
            }),
        };
        store
            .keep_link_preview(url, &found, Some((&[1, 2, 3], "image/png")), now)
            .unwrap();
        assert_eq!(store.kept_preview(url, now).unwrap(), Some(found.clone()));
        assert_eq!(
            store.preview_image(&key_of(url)).unwrap(),
            Some((vec![1, 2, 3], "image/png".into()))
        );
        let later = now + time::Duration::hours(25);
        assert_eq!(store.kept_preview(url, later).unwrap(), None);

        let empty = "https://example.com/empty";
        store
            .keep_link_preview(empty, &LinkPreviewView::Nothing, None, now)
            .unwrap();
        assert_eq!(
            store.kept_preview(empty, now).unwrap(),
            Some(LinkPreviewView::Nothing)
        );
        assert_eq!(
            store
                .kept_preview(empty, now + time::Duration::minutes(61))
                .unwrap(),
            None
        );
        assert_eq!(store.preview_image(&key_of(empty)).unwrap(), None);

        // Old ones go when others are fetched; all go when the org turns previews off.
        store.forget_link_previews(false, later).unwrap();
        assert_eq!(store.preview_image(&key_of(url)).unwrap(), None);
        store
            .keep_link_preview(url, &found, Some((&[1], "image/png")), now)
            .unwrap();
        store.forget_link_previews(true, now).unwrap();
        assert_eq!(store.kept_preview(url, now).unwrap(), None);
    }
}
