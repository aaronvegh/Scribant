//! Link previews over RPC (spec 8.1, decision 0055): external pages fetched by the server for
//! the user, kept for the org's members. And remote images in mail from outside, fetched for
//! a reader who asks (decision 0098).

use std::rc::Rc;

use capnp::Error;
use scribant_proto::scribant_capnp::{external_preview, previews};
use scribant_store::{MAX_PREVIEW_URL, PermissionContext};
use time::Duration;
use url::Url;

use super::Conn;
use super::convert::{object_id, refused};
use crate::previews::{Fetched, Preview};

/// How long a fetched preview is used before the page is fetched again.
const FOUND_FOR: Duration = Duration::hours(24);
/// How long an address with nothing to show is left before it is tried again.
const NONE_FOR: Duration = Duration::hours(1);

pub(crate) struct PreviewsImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
}

impl PreviewsImpl {
    pub(crate) const fn new(conn: Rc<Conn>, ctx: PermissionContext) -> Self {
        Self { conn, ctx }
    }

    /// What is kept for `url`, if it is still fresh: `Some(None)` for nothing to show.
    async fn kept(&self, url: &str) -> Result<Option<Option<Fetched>>, Error> {
        let Some(kept) = self
            .conn
            .shared
            .store
            .cached_preview(&self.ctx, url)
            .await
            .map_err(refused)?
        else {
            return Ok(None);
        };
        let age = self.conn.shared.store.now() - kept.fetched_at;
        let preview = kept
            .preview
            .and_then(|p| serde_json::from_value::<Preview>(p).ok());
        let fresh = if preview.is_some() {
            FOUND_FOR
        } else {
            NONE_FOR
        };
        if age > fresh {
            return Ok(None);
        }
        Ok(Some(preview.map(|preview| Fetched {
            preview,
            image: kept.image,
        })))
    }
}

fn write_found(mut b: external_preview::Builder<'_>, found: &Fetched) {
    let p = &found.preview;
    b.set_url(p.url.as_str());
    b.set_site_name(p.site_name.as_deref().unwrap_or_default());
    b.set_title(p.title.as_str());
    b.set_description(p.description.as_deref().unwrap_or_default());
    if let (Some(image), Some(media_type)) = (&found.image, &p.image_type) {
        b.set_image(image);
        b.set_image_type(media_type.as_str());
        let (width, height) = p.image_size.unwrap_or_default();
        b.set_image_width(width);
        b.set_image_height(height);
    }
}

impl previews::Server for PreviewsImpl {
    async fn external(
        self: Rc<Self>,
        params: previews::ExternalParams,
        mut results: previews::ExternalResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let text = params.get()?.get_url()?.to_str()?;
        if text.len() > MAX_PREVIEW_URL {
            return Err(Error::failed(format!(
                "malformed request: a link is at most {MAX_PREVIEW_URL} bytes"
            )));
        }
        let mut url = Url::parse(text)
            .map_err(|_| Error::failed("malformed request: not an address".into()))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::failed(
                "malformed request: only http and https links have previews".into(),
            ));
        }
        url.set_fragment(None);
        let shared = &self.conn.shared;
        if !shared
            .store
            .external_previews(&self.ctx)
            .await
            .map_err(refused)?
        {
            results.get().init_preview().set_off(());
            return Ok(());
        }
        let found = if shared.previews.allowed(&url) {
            if let Some(kept) = self.kept(url.as_str()).await? {
                kept
            } else {
                let fetched = shared.previews.fetch(&url).await;
                let preview = fetched
                    .as_ref()
                    .and_then(|f| serde_json::to_value(&f.preview).ok());
                let image = fetched.as_ref().and_then(|f| f.image.as_deref());
                shared
                    .store
                    .keep_preview(&self.ctx, url.as_str(), preview.as_ref(), image)
                    .await
                    .map_err(refused)?;
                fetched
            }
        } else {
            None
        };
        let mut preview = results.get().init_preview();
        match &found {
            Some(found) => write_found(preview.init_found(), found),
            None => preview.set_none(()),
        }
        Ok(())
    }

    async fn mail_image(
        self: Rc<Self>,
        params: previews::MailImageParams,
        mut results: previews::MailImageResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let item = object_id(params.get_item()?)?;
        let text = params.get_url()?.to_str()?;
        let shared = &self.conn.shared;
        let item = shared.store.get(&self.ctx, item).await.map_err(refused)?;
        let named = item.type_ref.name == scribant_model::builtin::mail_item()
            && item.body["remote_images"]
                .as_array()
                .is_some_and(|images| images.iter().any(|i| i.as_str() == Some(text)));
        if !named {
            return Err(Error::failed(
                "malformed request: the item names no such remote image".into(),
            ));
        }
        let url = Url::parse(text)
            .map_err(|_| Error::failed("malformed request: not an address".into()))?;
        if let Some(image) = shared.previews.mail_image(&url).await {
            let mut r = results.get();
            r.set_image(&image.bytes);
            r.set_media_type(image.media_type);
        }
        Ok(())
    }
}
