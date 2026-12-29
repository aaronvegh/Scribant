//! The org's policies (spec 10.2): what each is set to, who last changed it, and the one way
//! each is changed.
//!
//! Every policy has a safe default, every change is audited, and only Owners and Admins change
//! one (spec 4.11). The console shows who last changed a policy beside it, which is kept here:
//! the audit log has every change, and the server cannot read that.

use std::collections::HashMap;

use scribant_authz::{ExternalMail, OrgAction, SpaceCreation};
use scribant_model::PrincipalId;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};

/// The most devices a person may be limited to.
pub const MAX_DEVICES_LIMIT: u32 = 100;

/// A policy, set to a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// A new device waits for an Owner or Admin to approve it (spec 5.3). Off by default.
    DeviceApproval(bool),
    /// A device may keep its key in software, as the command line does (spec 5.3). On by
    /// default; off, such a device is refused when it enrols.
    SoftwareKeys(bool),
    /// The most devices one person may have enrolled (spec 2.3). None, the default, is no
    /// limit.
    MaxDevices(Option<u32>),
    /// Who may create spaces (spec 8.2).
    SpaceCreation(SpaceCreation),
    /// Who may send mail outside the org (spec 8.3).
    ExternalMail(ExternalMail),
    /// Previews of links from outside the org (spec 8.1). Turning them off forgets those kept.
    ExternalPreviews(bool),
    /// Senders see when their mail inside the org was read (spec 8.3).
    MailReceipts(bool),
    /// Emergency access waits for a second Owner or Admin (spec 4.11).
    EmergencyApproval(bool),
    /// Alerts reach iPhones and iPads through the relay (spec 5.10).
    MobilePush(bool),
    /// How many days something stays in the trash before it is purged (spec 4.7): 7, 30 or
    /// 90. 30 by default.
    TrashDays(u32),
    /// After how many days without connecting a device deletes what it holds of the org
    /// (spec 5.11): 30, 60 or 90, or never. 30 by default.
    WipeDays(Option<u32>),
    /// Whether the console's Getting Started is hidden (spec 10.1). Not a policy, but the
    /// org's to set in the same way: by an Owner or Admin, recorded with who did.
    StartedHidden(bool),
}

/// The trash periods an org may choose, in days.
const TRASH_DAYS: [u32; 3] = [7, 30, 90];
/// The times away after which a device wipes itself that an org may choose, in days.
const WIPE_DAYS: [u32; 3] = [30, 60, 90];

impl Policy {
    /// The policy's name: its column, and what the audit log calls it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DeviceApproval(_) => "device_approval",
            Self::SoftwareKeys(_) => "software_keys",
            Self::MaxDevices(_) => "max_devices",
            Self::SpaceCreation(_) => "space_creation",
            Self::ExternalMail(_) => "external_mail",
            Self::ExternalPreviews(_) => "external_previews",
            Self::MailReceipts(_) => "mail_receipts",
            Self::EmergencyApproval(_) => "emergency_approval",
            Self::MobilePush(_) => "mobile_push",
            Self::TrashDays(_) => "trash_days",
            Self::WipeDays(_) => "wipe_days",
            Self::StartedHidden(_) => "started_hidden",
        }
    }

    /// Whom a change to it reaches. Every device keeps the time after which it wipes itself,
    /// with its directory, which is sent again for a change that reaches the org; no other
    /// policy is a device's to know.
    const fn reach(self) -> Reach {
        match self {
            Self::WipeDays(_) => Reach::Org,
            _ => Reach::None,
        }
    }

    /// Refuses a value the policy does not take.
    fn check(self) -> Result<()> {
        let refused = |why: String| Err(StoreError::PolicyRefused(why));
        match self {
            Self::MaxDevices(Some(most)) if !(1..=MAX_DEVICES_LIMIT).contains(&most) => {
                refused(format!(
                    "a person's devices are limited to between 1 and {MAX_DEVICES_LIMIT}, or not at all"
                ))
            }
            Self::TrashDays(days) if !TRASH_DAYS.contains(&days) => {
                refused("the trash is kept for 7, 30 or 90 days".into())
            }
            Self::WipeDays(Some(days)) if !WIPE_DAYS.contains(&days) => {
                refused("a device is wiped after 30, 60 or 90 days away, or never".into())
            }
            _ => Ok(()),
        }
    }

    /// The value, as the audit log records it.
    fn value(self) -> Value {
        match self {
            Self::DeviceApproval(on)
            | Self::SoftwareKeys(on)
            | Self::ExternalPreviews(on)
            | Self::MailReceipts(on)
            | Self::EmergencyApproval(on)
            | Self::MobilePush(on)
            | Self::StartedHidden(on) => json!(on),
            Self::MaxDevices(most) | Self::WipeDays(most) => json!(most),
            Self::TrashDays(days) => json!(days),
            Self::SpaceCreation(who) => json!(who.as_str()),
            Self::ExternalMail(who) => json!(who.as_str()),
        }
    }
}

/// Who last changed a policy, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyChange {
    /// Who.
    pub by: PrincipalId,
    /// When.
    pub at: OffsetDateTime,
}

/// The org's policies as they stand.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a policy that is on or off"
)]
pub struct Policies {
    /// See [`Policy::DeviceApproval`].
    pub device_approval: bool,
    /// See [`Policy::SoftwareKeys`].
    pub software_keys: bool,
    /// See [`Policy::MaxDevices`].
    pub max_devices: Option<u32>,
    /// See [`Policy::SpaceCreation`].
    pub space_creation: SpaceCreation,
    /// See [`Policy::ExternalMail`].
    pub external_mail: ExternalMail,
    /// See [`Policy::ExternalPreviews`].
    pub external_previews: bool,
    /// See [`Policy::MailReceipts`].
    pub mail_receipts: bool,
    /// See [`Policy::EmergencyApproval`].
    pub emergency_approval: bool,
    /// See [`Policy::MobilePush`].
    pub mobile_push: bool,
    /// See [`Policy::TrashDays`].
    pub trash_days: u32,
    /// See [`Policy::WipeDays`].
    pub wipe_days: Option<u32>,
    /// See [`Policy::StartedHidden`].
    pub started_hidden: bool,
    /// Who last changed each policy that has been changed, by its name.
    pub changed: HashMap<String, PolicyChange>,
}

impl Store {
    /// The org's policies, with who last changed each. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn policies(&self, ctx: &PermissionContext) -> Result<Policies> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ManagePolicies)?;
        let row = sqlx::query(
            "SELECT device_approval, software_keys, max_devices, space_creation, external_mail, \
               external_previews, mail_receipts, emergency_approval, mobile_push, \
               trash_days, wipe_days, started_hidden \
             FROM orgs WHERE id = $1",
        )
        .bind(ctx.org().as_uuid())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::OrgNotFound)?;
        let mut changed = HashMap::new();
        for change in sqlx::query("SELECT policy, changed_by, changed_at FROM policy_changes")
            .fetch_all(&mut *tx)
            .await?
        {
            changed.insert(
                change.try_get("policy")?,
                PolicyChange {
                    by: PrincipalId::from_uuid(change.try_get("changed_by")?),
                    at: change.try_get("changed_at")?,
                },
            );
        }
        tx.commit().await?;
        let corrupt = |what: &str, value: &str| StoreError::Corrupt(format!("{what} {value:?}"));
        let space_creation: String = row.try_get("space_creation")?;
        let external_mail: String = row.try_get("external_mail")?;
        let max_devices: Option<i32> = row.try_get("max_devices")?;
        let days = |n: i32| u32::try_from(n).map_err(|_| corrupt("days", &n.to_string()));
        let wipe_days: Option<i32> = row.try_get("wipe_days")?;
        Ok(Policies {
            device_approval: row.try_get("device_approval")?,
            software_keys: row.try_get("software_keys")?,
            max_devices: max_devices
                .map(|most| {
                    u32::try_from(most).map_err(|_| corrupt("max_devices", &most.to_string()))
                })
                .transpose()?,
            space_creation: SpaceCreation::parse(&space_creation)
                .ok_or_else(|| corrupt("space_creation", &space_creation))?,
            external_mail: ExternalMail::parse(&external_mail)
                .ok_or_else(|| corrupt("external_mail", &external_mail))?,
            external_previews: row.try_get("external_previews")?,
            mail_receipts: row.try_get("mail_receipts")?,
            emergency_approval: row.try_get("emergency_approval")?,
            mobile_push: row.try_get("mobile_push")?,
            trash_days: days(row.try_get("trash_days")?)?,
            wipe_days: wipe_days.map(days).transpose()?,
            started_hidden: row.try_get("started_hidden")?,
            changed,
        })
    }

    /// Sets a policy (spec 10.2), records who did, and audits it. Needs an Owner or Admin.
    ///
    /// Turning link previews off forgets those kept. Requiring approval, refusing software
    /// keys and limiting devices bear on devices that enrol from now on: none already
    /// enrolled is revoked.
    ///
    /// # Errors
    /// If the actor may not, or the value is not one the policy takes.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn set_policy(&self, ctx: &PermissionContext, policy: Policy) -> Result<()> {
        policy.check()?;
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManagePolicies).await?;
        let org = ctx.org().as_uuid();
        // One literal statement for each, since a column cannot be bound.
        let set = match policy {
            Policy::DeviceApproval(on) => {
                sqlx::query("UPDATE orgs SET device_approval = $2 WHERE id = $1")
                    .bind(org)
                    .bind(on)
            }
            Policy::SoftwareKeys(on) => {
                sqlx::query("UPDATE orgs SET software_keys = $2 WHERE id = $1")
                    .bind(org)
                    .bind(on)
            }
            Policy::MaxDevices(most) => {
                let most = most
                    .map(i32::try_from)
                    .transpose()
                    .map_err(|_| StoreError::PolicyRefused("too many devices".into()))?;
                sqlx::query("UPDATE orgs SET max_devices = $2 WHERE id = $1")
                    .bind(org)
                    .bind(most)
            }
            Policy::SpaceCreation(who) => {
                sqlx::query("UPDATE orgs SET space_creation = $2 WHERE id = $1")
                    .bind(org)
                    .bind(who.as_str())
            }
            Policy::ExternalMail(who) => {
                sqlx::query("UPDATE orgs SET external_mail = $2 WHERE id = $1")
                    .bind(org)
                    .bind(who.as_str())
            }
            Policy::ExternalPreviews(on) => {
                sqlx::query("UPDATE orgs SET external_previews = $2 WHERE id = $1")
                    .bind(org)
                    .bind(on)
            }
            Policy::MailReceipts(on) => {
                sqlx::query("UPDATE orgs SET mail_receipts = $2 WHERE id = $1")
                    .bind(org)
                    .bind(on)
            }
            Policy::EmergencyApproval(on) => {
                sqlx::query("UPDATE orgs SET emergency_approval = $2 WHERE id = $1")
                    .bind(org)
                    .bind(on)
            }
            Policy::MobilePush(on) => sqlx::query("UPDATE orgs SET mobile_push = $2 WHERE id = $1")
                .bind(org)
                .bind(on),
            Policy::TrashDays(days) => sqlx::query("UPDATE orgs SET trash_days = $2 WHERE id = $1")
                .bind(org)
                .bind(i32::try_from(days).unwrap_or(i32::MAX)),
            Policy::StartedHidden(hidden) => {
                sqlx::query("UPDATE orgs SET started_hidden = $2 WHERE id = $1")
                    .bind(org)
                    .bind(hidden)
            }
            Policy::WipeDays(days) => sqlx::query("UPDATE orgs SET wipe_days = $2 WHERE id = $1")
                .bind(org)
                .bind(days.map(|d| i32::try_from(d).unwrap_or(i32::MAX))),
        };
        set.execute(&mut *tx).await?;
        if policy == Policy::ExternalPreviews(false) {
            sqlx::query("DELETE FROM link_previews WHERE org_id = $1")
                .bind(org)
                .execute(&mut *tx)
                .await?;
        }
        changed(&mut tx, ctx, policy, now).await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Keeps who changed `policy`, and when, and audits the change with its new value.
async fn changed(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ctx: &PermissionContext,
    policy: Policy,
    now: OffsetDateTime,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO policy_changes (org_id, policy, changed_by, changed_at) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (org_id, policy) DO UPDATE \
           SET changed_by = EXCLUDED.changed_by, changed_at = EXCLUDED.changed_at",
    )
    .bind(ctx.org().as_uuid())
    .bind(policy.name())
    .bind(ctx.actor().as_uuid())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let mut details = serde_json::Map::new();
    details.insert(policy.name().to_owned(), policy.value());
    journal::record(
        tx,
        ctx.org(),
        Some(ctx.actor()),
        Change {
            kind: "policy_changed",
            object: None,
            principal: None,
            reach: policy.reach(),
            properties: None,
            details: Value::Object(details),
        },
    )
    .await?;
    Ok(())
}
