//! Plugins' settings: a small key-value store for each plugin's configuration in an org (spec
//! 7.3, decision 0029).
//!
//! The store does not decide who may change a plugin's settings: the plugin does, through the
//! SDK, as it decides everything else about its own logic. The store requires an active member
//! of the org, keeps each plugin to [`MAX_SETTINGS_BYTES`], and audits every change by key,
//! never by value. A secret value arrives already sealed by the server with the instance
//! master key, and is stored only so.

use scribant_model::Namespace;
use serde_json::{Value, json};
use sqlx::Row;

use crate::Store;
use crate::audit;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};

/// The most a plugin's settings may hold in one org, counting keys and values (spec 7.9).
pub const MAX_SETTINGS_BYTES: usize = 1024 * 1024;

/// The longest key, in characters.
pub const MAX_SETTING_KEY_CHARS: usize = 128;

/// A setting's value as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredSetting {
    /// A value kept in clear.
    Plain(Value),
    /// A secret, sealed by the server.
    Sealed(Vec<u8>),
}

impl StoredSetting {
    fn size(&self) -> usize {
        match self {
            Self::Plain(value) => value.to_string().len(),
            Self::Sealed(bytes) => bytes.len(),
        }
    }
}

fn check_key(key: &str) -> Result<()> {
    let chars = key.chars().count();
    if chars == 0 || chars > MAX_SETTING_KEY_CHARS || key.chars().any(char::is_control) {
        return Err(StoreError::SettingRefused(format!(
            "a setting's key is 1 to {MAX_SETTING_KEY_CHARS} characters, without control characters"
        )));
    }
    Ok(())
}

impl Store {
    /// `plugin`'s setting `key` in the actor's org, if it is set.
    ///
    /// # Errors
    /// If the actor is not an active member, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn setting(
        &self,
        ctx: &PermissionContext,
        plugin: &Namespace,
        key: &str,
    ) -> Result<Option<StoredSetting>> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let row =
            sqlx::query("SELECT value, sealed FROM plugin_settings WHERE plugin = $1 AND key = $2")
                .bind(plugin.as_str())
                .bind(key)
                .fetch_optional(&mut *tx)
                .await?;
        tx.commit().await?;
        row.map(|row| {
            let value: Option<Value> = row.try_get("value")?;
            let sealed: Option<Vec<u8>> = row.try_get("sealed")?;
            match (value, sealed) {
                (Some(v), None) => Ok(StoredSetting::Plain(v)),
                (None, Some(s)) => Ok(StoredSetting::Sealed(s)),
                _ => Err(StoreError::Corrupt(
                    "a setting is both plain and sealed".into(),
                )),
            }
        })
        .transpose()
    }

    /// `plugin`'s setting keys in the actor's org, in order, each with whether it is secret.
    ///
    /// # Errors
    /// If the actor is not an active member, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn setting_keys(
        &self,
        ctx: &PermissionContext,
        plugin: &Namespace,
    ) -> Result<Vec<(String, bool)>> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let rows = sqlx::query(
            "SELECT key, sealed IS NOT NULL AS secret FROM plugin_settings WHERE plugin = $1 ORDER BY key",
        )
        .bind(plugin.as_str())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter()
            .map(|r| Ok((r.try_get("key")?, r.try_get("secret")?)))
            .collect()
    }

    /// Sets `plugin`'s setting `key` in the actor's org, audited by key alone.
    ///
    /// # Errors
    /// [`StoreError::SettingRefused`] for a bad key, or if the plugin's settings would grow past
    /// [`MAX_SETTINGS_BYTES`]; or if the actor is not an active member.
    #[tracing::instrument(skip(self, value), fields(org = %ctx.org()))]
    pub async fn set_setting(
        &self,
        ctx: &PermissionContext,
        plugin: &Namespace,
        key: &str,
        value: &StoredSetting,
    ) -> Result<()> {
        check_key(key)?;
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let others: i64 = sqlx::query(
            "SELECT coalesce(sum(octet_length(key) + coalesce(octet_length(value::text), 0) + coalesce(octet_length(sealed), 0)), 0)::bigint AS n \
             FROM plugin_settings WHERE plugin = $1 AND key <> $2",
        )
        .bind(plugin.as_str())
        .bind(key)
        .fetch_one(&mut *tx)
        .await?
        .try_get("n")?;
        let total = usize::try_from(others)
            .unwrap_or(usize::MAX)
            .saturating_add(key.len())
            .saturating_add(value.size());
        if total > MAX_SETTINGS_BYTES {
            return Err(StoreError::SettingRefused(format!(
                "a plugin's settings hold at most {MAX_SETTINGS_BYTES} bytes"
            )));
        }
        let (plain, sealed) = match value {
            StoredSetting::Plain(v) => (Some(v), None),
            StoredSetting::Sealed(s) => (None, Some(s)),
        };
        sqlx::query(
            "INSERT INTO plugin_settings (org_id, plugin, key, value, sealed, updated_at, updated_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (org_id, plugin, key) DO UPDATE SET value = excluded.value, sealed = excluded.sealed, \
             updated_at = excluded.updated_at, updated_by = excluded.updated_by",
        )
        .bind(ctx.org().as_uuid())
        .bind(plugin.as_str())
        .bind(key)
        .bind(plain)
        .bind(sealed)
        .bind(now)
        .bind(ctx.actor().as_uuid())
        .execute(&mut *tx)
        .await?;
        audit::append(
            &mut tx,
            audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "plugin_setting_set",
                object: None,
                // The key, never the value, which may be a secret.
                details: json!({
                    "plugin": plugin,
                    "key": key,
                    "secret": matches!(value, StoredSetting::Sealed(_)),
                }),
                event_seq: None,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Removes `plugin`'s setting `key` in the actor's org. Returns whether it was set.
    ///
    /// # Errors
    /// If the actor is not an active member, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn delete_setting(
        &self,
        ctx: &PermissionContext,
        plugin: &Namespace,
        key: &str,
    ) -> Result<bool> {
        let (mut tx, _) = self.begin_write(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let removed = sqlx::query("DELETE FROM plugin_settings WHERE plugin = $1 AND key = $2")
            .bind(plugin.as_str())
            .bind(key)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        if removed {
            audit::append(
                &mut tx,
                audit::Record {
                    org: ctx.org(),
                    actor: Some(ctx.actor()),
                    action: "plugin_setting_deleted",
                    object: None,
                    details: json!({ "plugin": plugin, "key": key }),
                    event_seq: None,
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(removed)
    }
}
