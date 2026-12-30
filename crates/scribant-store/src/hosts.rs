//! An org's host names, and moving it to a new one (spec 5.2, decision 0199).
//!
//! One name is the org's main address: every device is told it with its directory and moves to
//! it by itself, once the server there has proved that it holds the org's key. The others still
//! answer, for devices that have not moved, until each is removed.
//!
//! These are done from the server's machine, as setting up the org is, so they take no
//! permission context. They are audited as done there, by nobody in the org.

use scribant_model::OrgId;
use serde_json::json;
use sqlx::Row as _;

use crate::journal::{self, Change, Reach};
use crate::{Result, Store, StoreError, check_host};

/// One of an org's host names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgHost {
    /// The name.
    pub host: String,
    /// Whether it is the org's main address.
    pub main: bool,
    /// How many devices that may still sign in did so here last.
    pub devices: u64,
}

/// How many devices use `$1` last: those of active people that are active or wait for approval.
/// One that has never signed in may be waiting at any name, so it counts at each.
macro_rules! devices_at {
    ($host:literal) => {
        concat!(
            "(SELECT count(*) FROM devices d JOIN users u ON u.id = d.user_id \
              WHERE d.state <> 'revoked' AND u.active AND coalesce(d.host, ",
            $host,
            ") = ",
            $host,
            ")"
        )
    };
}

impl Store {
    /// The org's host names, its main address first.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn org_hosts(&self, org: OrgId) -> Result<Vec<OrgHost>> {
        let mut tx = self.begin(org).await?;
        let rows = sqlx::query(concat!(
            "SELECT h.host, h.main, ",
            devices_at!("h.host"),
            " AS devices FROM org_hosts h WHERE h.org_id = $1 ORDER BY h.main DESC, h.host"
        ))
        .bind(org.as_uuid())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter()
            .map(|row| {
                let devices: i64 = row.try_get("devices")?;
                Ok(OrgHost {
                    host: row.try_get("host")?,
                    main: row.try_get("main")?,
                    devices: u64::try_from(devices).unwrap_or(0),
                })
            })
            .collect()
    }

    /// Makes `to` the org's main address, adding it if the org does not have it yet. Every
    /// device is told, and the name the org had still answers. Returns whether anything
    /// changed.
    ///
    /// # Errors
    /// [`StoreError::HostTaken`] if another org has the name; if it is not a host name; or if
    /// the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn move_org(&self, org: OrgId, to: &str) -> Result<bool> {
        let to = check_host(to)?;
        let (mut tx, _) = self.begin_write(org).await?;
        let from: String =
            sqlx::query_scalar("SELECT host FROM org_hosts WHERE org_id = $1 AND main")
                .bind(org.as_uuid())
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(StoreError::OrgNotFound)?;
        if from == to {
            return Ok(false);
        }
        sqlx::query("INSERT INTO org_hosts (host, org_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(&to)
            .bind(org.as_uuid())
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE org_hosts SET main = false WHERE org_id = $1 AND main")
            .bind(org.as_uuid())
            .execute(&mut *tx)
            .await?;
        // Host names are readable by all, but only the org's own rows can be written: another
        // org's name is left as it is, and nothing here is kept.
        let moved = sqlx::query("UPDATE org_hosts SET main = true WHERE org_id = $1 AND host = $2")
            .bind(org.as_uuid())
            .bind(&to)
            .execute(&mut *tx)
            .await?;
        if moved.rows_affected() == 0 {
            return Err(StoreError::HostTaken(to));
        }
        // It reaches the org, so that every connected device is sent its directory again.
        journal::record(
            &mut tx,
            org,
            None,
            Change {
                kind: "address_moved",
                object: None,
                principal: None,
                reach: Reach::Org,
                properties: None,
                details: json!({ "address": to, "from": from }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Takes the host name `host` from the org: the server no longer answers there. Unless
    /// `with_devices`, it is refused while devices still use it, as they would have to be
    /// enrolled again.
    ///
    /// # Errors
    /// [`StoreError::HostInUse`] if devices use it; [`StoreError::HostIsMain`] if it is the
    /// org's main address; [`StoreError::HostNotFound`] if the org does not have it; or if
    /// the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn remove_org_host(&self, org: OrgId, host: &str, with_devices: bool) -> Result<()> {
        let host = check_host(host)?;
        let (mut tx, _) = self.begin_write(org).await?;
        let row = sqlx::query(concat!(
            "SELECT main, ",
            devices_at!("$2"),
            " AS devices FROM org_hosts WHERE org_id = $1 AND host = $2"
        ))
        .bind(org.as_uuid())
        .bind(&host)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StoreError::HostNotFound(host.clone()))?;
        if row.try_get::<bool, _>("main")? {
            return Err(StoreError::HostIsMain(host));
        }
        let devices: i64 = row.try_get("devices")?;
        if devices > 0 && !with_devices {
            return Err(StoreError::HostInUse {
                host,
                devices: u64::try_from(devices).unwrap_or(0),
            });
        }
        sqlx::query("DELETE FROM org_hosts WHERE org_id = $1 AND host = $2")
            .bind(org.as_uuid())
            .bind(&host)
            .execute(&mut *tx)
            .await?;
        journal::record(
            &mut tx,
            org,
            None,
            Change {
                kind: "address_removed",
                object: None,
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "address": host, "devices": devices }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
