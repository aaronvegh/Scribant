//! The org's home (spec 8.2, decision 0061): an open space named for the org, holding #home, a
//! channel every member is in. The server makes them at start, through Chat, for an org that has
//! none. The store keeps which they are, and refuses to trash, move, close or archive them, so
//! that the place that reaches everyone stays.

use scribant_authz::OrgAction;
use scribant_model::ObjectId;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};

/// The org's home: its space and its #home channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Home {
    /// The open space named for the org.
    pub space: ObjectId,
    /// Its #home channel, which every member is in.
    pub channel: ObjectId,
}

/// The org's home as [`Store::reserve_home`] finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeState {
    /// Its ids.
    pub home: Home,
    /// Whether its space exists.
    pub space_made: bool,
    /// Whether its channel exists.
    pub channel_made: bool,
}

/// The ids kept for the org's home, made or not.
pub(crate) async fn kept(tx: &mut Transaction<'_, Postgres>) -> Result<Option<Home>> {
    let Some(row) = sqlx::query(
        "SELECT home_space, home_channel FROM orgs WHERE id = coldline_current_org() \
         AND home_space IS NOT NULL",
    )
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(Home {
        space: ObjectId::from_uuid(row.try_get("home_space")?),
        channel: ObjectId::from_uuid(row.try_get("home_channel")?),
    }))
}

/// The org's home once it is made: both its space and its channel exist.
pub(crate) async fn made(tx: &mut Transaction<'_, Postgres>) -> Result<Option<Home>> {
    let Some(home) = kept(tx).await? else {
        return Ok(None);
    };
    let both: i64 = sqlx::query_scalar("SELECT count(*) FROM objects WHERE id = ANY($1)")
        .bind([home.space.as_uuid(), home.channel.as_uuid()].as_slice())
        .fetch_one(&mut **tx)
        .await?;
    Ok((both == 2).then_some(home))
}

/// Refuses to trash, move, close or archive the org's home space or channel.
pub(crate) async fn refuse_if_home(tx: &mut Transaction<'_, Postgres>, id: ObjectId) -> Result<()> {
    match kept(tx).await? {
        Some(home) if home.space == id || home.channel == id => Err(StoreError::Home),
        _ => Ok(()),
    }
}

impl Store {
    /// The org's home as it stands: the ids kept for it, or two new ones, kept now, and which
    /// of its space and channel exist. The server makes whichever does not exist yet, with
    /// these ids, so that a start cut short finishes the same home the next time. Needs an
    /// Owner or Admin, as setting the org up is theirs.
    ///
    /// # Errors
    /// If the actor may not, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn reserve_home(&self, ctx: &PermissionContext) -> Result<HomeState> {
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManagePolicies).await?;
        let home = if let Some(home) = kept(&mut tx).await? {
            home
        } else {
            let home = Home {
                space: ObjectId::generate(),
                channel: ObjectId::generate(),
            };
            sqlx::query("UPDATE orgs SET home_space = $2, home_channel = $3 WHERE id = $1")
                .bind(ctx.org().as_uuid())
                .bind(home.space.as_uuid())
                .bind(home.channel.as_uuid())
                .execute(&mut *tx)
                .await?;
            home
        };
        let existing: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM objects WHERE id = ANY($1)")
            .bind([home.space.as_uuid(), home.channel.as_uuid()].as_slice())
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(HomeState {
            home,
            space_made: existing.contains(&home.space.as_uuid()),
            channel_made: existing.contains(&home.channel.as_uuid()),
        })
    }
}
