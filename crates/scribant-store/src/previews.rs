//! External link previews (spec 8.1, 10.2, decision 0055): the org's policy, and the previews
//! the server fetched, kept for the org's members so that one address is fetched once.
//!
//! The store keeps a preview as JSON it does not read; the server decides its shape.

use serde_json::Value;
use sqlx::Row as _;
use time::OffsetDateTime;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};

/// The longest address kept, in bytes.
pub const MAX_PREVIEW_URL: usize = 2048;

/// How long a fetched preview is kept, in days.
pub const PREVIEW_DAYS: i32 = 7;

/// A preview the server fetched.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedPreview {
    /// When it was fetched.
    pub fetched_at: OffsetDateTime,
    /// The preview, or none if the address had nothing to show.
    pub preview: Option<Value>,
    /// Its image, re-encoded, if it has one.
    pub image: Option<Vec<u8>>,
}

impl Store {
    /// Whether the org shows previews of external links (spec 10.2).
    ///
    /// # Errors
    /// If the org does not exist, or the database fails.
    pub async fn external_previews(&self, ctx: &PermissionContext) -> Result<bool> {
        let mut tx = self.begin(ctx.org()).await?;
        let on: bool = sqlx::query("SELECT external_previews FROM orgs WHERE id = $1")
            .bind(ctx.org().as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?
            .try_get("external_previews")?;
        tx.commit().await?;
        Ok(on)
    }

    /// Turns previews of external links on or off for the org (spec 10.2). Needs an Owner or
    /// Admin. Turning them off forgets the previews already fetched.
    ///
    /// # Errors
    /// If the actor may not.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn set_external_previews(&self, ctx: &PermissionContext, on: bool) -> Result<()> {
        self.set_policy(ctx, crate::policies::Policy::ExternalPreviews(on))
            .await
    }

    /// The preview fetched for `url`, if one is kept.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn cached_preview(
        &self,
        ctx: &PermissionContext,
        url: &str,
    ) -> Result<Option<CachedPreview>> {
        let mut tx = self.begin(ctx.org()).await?;
        let row = sqlx::query(
            "SELECT fetched_at, preview, image FROM link_previews WHERE org_id = $1 AND url = $2",
        )
        .bind(ctx.org().as_uuid())
        .bind(url)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(|r| {
            Ok(CachedPreview {
                fetched_at: r.try_get("fetched_at")?,
                preview: r.try_get("preview")?,
                image: r.try_get("image")?,
            })
        })
        .transpose()
    }

    /// Keeps what was fetched for `url`, replacing what was kept.
    ///
    /// # Errors
    /// If `url` is longer than [`MAX_PREVIEW_URL`], or the database fails.
    pub async fn keep_preview(
        &self,
        ctx: &PermissionContext,
        url: &str,
        preview: Option<&Value>,
        image: Option<&[u8]>,
    ) -> Result<()> {
        if url.len() > MAX_PREVIEW_URL {
            return Err(StoreError::PreviewRefused(format!(
                "a link preview's address is at most {MAX_PREVIEW_URL} bytes"
            )));
        }
        let mut tx = self.begin(ctx.org()).await?;
        sqlx::query(
            "INSERT INTO link_previews (org_id, url, fetched_at, preview, image) \
             VALUES ($1, $2, $5, $3, $4) ON CONFLICT (org_id, url) DO UPDATE \
             SET fetched_at = excluded.fetched_at, preview = excluded.preview, image = excluded.image",
        )
        .bind(ctx.org().as_uuid())
        .bind(url)
        .bind(preview)
        .bind(image)
        .bind(self.now())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
