//! The oldest release that can use a database (spec 6.10, decision 0200).
//!
//! A release only adds to the database, and takes away only what the release before it had
//! stopped using. So a version can run on a database that a newer one has added to, until
//! something it uses is taken away. The migration that takes it away raises `schema_floor` to
//! the release that stopped using it, and a version older than that refuses the database.

use sqlx::PgPool;

use crate::{Result, StoreError};

/// A version's three numbers. Anything else is older than every release.
fn numbers(version: &str) -> (u32, u32, u32) {
    let mut parts = version.split('.').map(|p| p.parse().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    (next(), next(), next())
}

/// Refuses a database that this version is too old for.
pub(crate) async fn check(pool: &PgPool) -> Result<()> {
    let has: bool = sqlx::query_scalar("SELECT to_regclass('schema_floor') IS NOT NULL")
        .fetch_one(pool)
        .await?;
    if !has {
        return Ok(());
    }
    let floor: Option<String> = sqlx::query_scalar("SELECT release FROM schema_floor")
        .fetch_optional(pool)
        .await?;
    match floor {
        Some(floor) if numbers(&floor) > numbers(env!("CARGO_PKG_VERSION")) => {
            Err(StoreError::DatabaseTooNew(floor))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::numbers;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        assert!(numbers("1.0.0") > numbers("0.99.0"));
        assert_eq!(numbers("0.6.1"), (0, 6, 1));
        assert_eq!(numbers("nonsense"), (0, 0, 0));
    }
}
