//! Admin tasks from an Owner's or Admin's device (spec 10.1, decision 0042): people, codes,
//! org roles, devices, groups, parked jobs, and mail domains with their external addresses. Each needs the server; the server decides who
//! may do what, and refuses everyone else.
//!
//! These serve `scribant admin`, so their results are plain data for printing or JSON, not
//! views for the app.

use scribant_proto::convert;
use scribant_proto::scribant_capnp::{mail_address, mail_domain};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use scribant_model::{EnrolmentCode, EnrolmentLink};

use crate::client::Account;
use crate::error::{ClientError, Result};

/// A person added, with their first enrolment code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Invited {
    /// Their user id.
    pub user: String,
    /// The code, shown once, to give them outside Scribant.
    pub code: String,
    /// When the code lapses.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// An enrolment code for an existing person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Code {
    /// The code, shown once.
    pub code: String,
    /// When it lapses.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// A person, as the console's People lists them (spec 10.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConsolePerson {
    /// Their id.
    pub id: String,
    /// Their name.
    pub name: String,
    /// Whether they may sign in. Someone disabled has left; their work stays.
    pub active: bool,
    /// When they were added to the org.
    #[serde(with = "time::serde::rfc3339")]
    pub added_at: OffsetDateTime,
    /// The org roles they hold: `owner`, `admin` or `auditor`. None is a Member.
    pub roles: Vec<String>,
    /// The groups they were put in, without All Members, which holds everyone.
    pub groups: Vec<String>,
    /// How many of their devices may sign in.
    pub devices: u32,
    /// Whether a device of theirs ever enrolled. Someone with none yet is invited.
    pub enrolled: bool,
    /// When any of their devices last signed in, if one has.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
    /// The code an Owner or Admin issued for them that still works, if there is one: their
    /// invitation, or a code to recover their account. The code itself is shown only once, when
    /// it is made.
    pub code: Option<PendingCode>,
}

/// The org's policies (spec 10.2), with who last changed each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a policy that is on or off"
)]
pub struct Policies {
    /// A new device waits for an Owner or Admin to approve it.
    pub device_approval: bool,
    /// A device may keep its key in software, as the command line does.
    pub software_keys: bool,
    /// The most devices one person may have enrolled, if they are limited.
    pub max_devices: Option<u32>,
    /// Who may create spaces: `members` or `admins`.
    pub space_creation: String,
    /// Who may send mail outside the org: `members`, `admins` or `nobody`.
    pub external_mail: String,
    /// Previews of links from outside the org.
    pub external_previews: bool,
    /// Senders see when their mail inside the org was read.
    pub mail_receipts: bool,
    /// Emergency access waits for a second Owner or Admin.
    pub emergency_approval: bool,
    /// Alerts reach iPhones and iPads through the relay.
    pub mobile_push: bool,
    /// How many days something stays in the trash before it is deleted for good.
    pub trash_days: u32,
    /// After how many days without connecting a device deletes what it holds of the org;
    /// none is never.
    pub wipe_days: Option<u32>,
    /// Whether the console's Getting Started is hidden.
    pub started_hidden: bool,
    /// Who last changed each policy that has been changed, by its name.
    pub changed: Vec<PolicyChanged>,
}

/// Who last changed a policy, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PolicyChanged {
    /// The policy's name, as the audit log has it: `device_approval`, `max_devices`.
    pub policy: String,
    /// Who changed it.
    pub by: String,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// A policy, set to a value (spec 10.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyValue {
    /// A new device waits for an Owner or Admin to approve it.
    DeviceApproval(bool),
    /// A device may keep its key in software.
    SoftwareKeys(bool),
    /// The most devices one person may have enrolled; none is no limit.
    MaxDevices(Option<u32>),
    /// Who may create spaces: `members` or `admins`.
    SpaceCreation(String),
    /// Who may send mail outside the org: `members`, `admins` or `nobody`.
    ExternalMail(String),
    /// Previews of links from outside the org.
    ExternalPreviews(bool),
    /// Senders see when their mail inside the org was read.
    MailReceipts(bool),
    /// Emergency access waits for a second Owner or Admin.
    EmergencyApproval(bool),
    /// Alerts reach iPhones and iPads through the relay.
    MobilePush(bool),
    /// How many days the trash is kept: 7, 30 or 90.
    TrashDays(u32),
    /// After how many days away a device wipes itself: 30, 60 or 90; none is never.
    WipeDays(Option<u32>),
    /// Whether the console's Getting Started is hidden.
    StartedHidden(bool),
}

/// A space, as the console's Spaces lists it (spec 10.1): what is known about it, and nothing
/// in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConsoleSpace {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it is for, when someone has said.
    pub description: Option<String>,
    /// Whether every member is in it. A restricted space reaches only those it is shared with.
    pub open: bool,
    /// Whether it is the org's home, which is never trashed, moved, closed or archived.
    pub home: bool,
    /// Whether it is archived: read-only, with everything in it, until it is brought back.
    pub archived: bool,
    /// When it was made.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// The people and groups made Manager of it.
    pub managers: Vec<String>,
    /// How many people who may sign in it reaches.
    pub people: u32,
    /// How many things are in it that have not been trashed.
    pub items: u64,
    /// The bytes of its files, every version kept, content that files share counted once.
    pub bytes: u64,
    /// When it, or anything in it, last changed.
    #[serde(with = "time::serde::rfc3339")]
    pub changed_at: OffsetDateTime,
}

/// One row of the org's audit log (spec 6.12), as an Owner, an Admin or an Auditor reads it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AuditEntry {
    /// Its place in the org's chain, from 1.
    pub seq: u64,
    /// When it was written.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Who did it; nobody for what the server did itself.
    pub actor: Option<String>,
    /// What was done, as the server names it: `grant`, `device_revoked`, `policy_changed`.
    pub action: String,
    /// What it was done to, if that is an object.
    pub object: Option<String>,
    /// What else is recorded of it. Never content.
    pub details: serde_json::Value,
    /// The row's hash, in hex, which covers it and the row before it.
    pub hash: String,
}

/// Which rows of the audit log to read: every condition given must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditQuery {
    /// Only rows before this one; none for the newest.
    pub before: Option<u64>,
    /// At most this many, never more than 1000; 0 for 100.
    pub limit: u32,
    /// Only what this person did, by id.
    pub actor: Option<String>,
    /// Only this action.
    pub action: Option<String>,
    /// Only what was done to this object, by id.
    pub object: Option<String>,
    /// Only rows written at or after this time.
    pub from: Option<OffsetDateTime>,
    /// Only rows written before this time.
    pub to: Option<OffsetDateTime>,
    /// Only rows whose action or details hold this text.
    pub text: Option<String>,
    /// The rows are being taken out of the org as an export, which is audited.
    pub export: bool,
}

/// How the org's audit chain stands (spec 6.12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditChain {
    /// How many rows it has.
    pub rows: u64,
    /// The newest row's hash, in hex, to keep somewhere else: another hash for the same
    /// number of rows, later, means the log was rewritten.
    pub head: Option<String>,
    /// The first row that does not match its contents or the row before it; none if every
    /// row holds.
    pub broken_at: Option<u64>,
}

/// What offboarding someone did (spec 10.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Offboarded {
    /// How many objects the successor now owns in the leaver's place.
    pub reowned: u64,
    /// How many of the leaver's claims in role mailboxes went to the successor.
    pub claims_handed: u64,
    /// How many went back to their mailbox's group.
    pub claims_released: u64,
}

/// A request for emergency access (spec 4.11), and what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmergencyRequest {
    /// Its id.
    pub id: String,
    /// What access was asked to.
    pub object: String,
    /// The object's type.
    pub object_type: String,
    /// The object's name, if it is a space.
    pub space_name: Option<String>,
    /// Who asked.
    pub requester: String,
    /// Why, in their words.
    pub reason: String,
    /// How long access lasts once it opens.
    pub hours: u32,
    /// `waiting` for a second Owner or Admin, `granted`, `refused`, `withdrawn` or `ended`.
    pub state: String,
    /// When it was asked.
    #[serde(with = "time::serde::rfc3339")]
    pub requested_at: OffsetDateTime,
    /// Who approved or refused it, or ended it early.
    pub decided_by: Option<String>,
    /// When they did.
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    /// When access ends, or ended, if it opened.
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
}

fn read_emergency(
    r: scribant_proto::scribant_capnp::emergency_request::Reader<'_>,
) -> Result<EmergencyRequest> {
    let space = convert::text(r.get_space_name()?).map_err(protocol)?;
    let decided_by = r.get_decided_by()?;
    let at = |micros: i64| -> Result<Option<OffsetDateTime>> {
        if micros == 0 {
            Ok(None)
        } else {
            time_of(micros).map(Some)
        }
    };
    Ok(EmergencyRequest {
        id: read_id(r.get_id()?)?,
        object: read_id(r.get_object()?)?,
        object_type: convert::text(r.get_object_type()?).map_err(protocol)?,
        space_name: (!space.is_empty()).then_some(space),
        requester: read_id(r.get_requester()?)?,
        reason: convert::text(r.get_reason()?).map_err(protocol)?,
        hours: r.get_hours(),
        state: convert::text(r.get_state()?).map_err(protocol)?,
        requested_at: time_of(r.get_requested_at())?,
        decided_by: if decided_by.is_empty() {
            None
        } else {
            Some(read_id(decided_by)?)
        },
        decided_at: at(r.get_decided_at())?,
        expires_at: at(r.get_expires_at())?,
    })
}

/// The org's health in numbers (spec 10.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Health {
    /// The org's jobs that are due or running, by kind, the longest list first.
    pub jobs: Vec<JobBacklog>,
    /// How many pieces of file content are kept, content that files share counted once.
    pub contents: u64,
    /// Their bytes.
    pub content_bytes: u64,
    /// The bytes of the whole database, every org of the instance together.
    pub database_bytes: u64,
    /// The last event the search index reflects.
    pub indexed: u64,
    /// The org's latest event. The index is behind by the difference.
    pub index_head: u64,
}

impl Health {
    /// How many events the search index has yet to take in.
    #[must_use]
    pub const fn index_behind(&self) -> u64 {
        self.index_head.saturating_sub(self.indexed)
    }
}

/// The jobs of one kind that are due or running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobBacklog {
    /// The kind, as the queue names it.
    pub kind: String,
    /// How many are due or running.
    pub waiting: u64,
    /// When the one that has waited longest was due.
    #[serde(with = "time::serde::rfc3339")]
    pub oldest_due_at: OffsetDateTime,
}

/// An enrolment code that has not been used, withdrawn or left to expire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PendingCode {
    /// When it was issued.
    #[serde(with = "time::serde::rfc3339")]
    pub issued_at: OffsetDateTime,
    /// When it stops working.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// One of a person's devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceEntry {
    /// Its id.
    pub id: String,
    /// Whose it is.
    pub user: String,
    /// Its name, as it enrolled.
    pub name: String,
    /// Its platform, such as macos.
    pub platform: String,
    /// `hardware` or `software`.
    pub key_kind: String,
    /// `pending`, `active` or `revoked`.
    pub state: String,
    /// When it enrolled.
    #[serde(with = "time::serde::rfc3339")]
    pub added_at: OffsetDateTime,
    /// When it last signed in, if ever.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_seen_at: Option<OffsetDateTime>,
    /// When it was revoked, if it was.
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
}

/// A person who holds an org role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoleHolder {
    /// Their user id.
    pub user: String,
    /// `owner`, `admin` or `auditor`.
    pub role: String,
}

/// The server's version, and the release that waits for it, if its feed names one (decision
/// 0189).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerVersion {
    /// The version the server runs.
    pub version: String,
    /// The newest release after it.
    pub waiting: Option<WaitingRelease>,
    /// When the server last read its releases feed, if it has.
    #[serde(with = "time::serde::rfc3339::option")]
    pub read_at: Option<OffsetDateTime>,
    /// Whether an Owner can have the server upgraded from here (decision 0200).
    pub can_upgrade: bool,
    /// The newest upgrade asked for from here.
    pub upgrade: Option<UpgradeRun>,
}

/// An upgrade of the server that an Owner asked for (decision 0200).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpgradeRun {
    /// Who asked, if they are of this org.
    pub asked_by: Option<String>,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub asked_at: OffsetDateTime,
    /// The version that ran.
    pub from: String,
    /// The version asked for.
    pub version: String,
    /// When it began.
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    /// What is being done, or was last: `backup`, `fetch`, `start` or `back`.
    pub step: Option<String>,
    /// When the backup taken first was made.
    #[serde(with = "time::serde::rfc3339::option")]
    pub backup_at: Option<OffsetDateTime>,
    /// From when the server was away.
    #[serde(with = "time::serde::rfc3339::option")]
    pub away_from: Option<OffsetDateTime>,
    /// When it ended.
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    /// How: `done`; `stopped`, with nothing changed; `undone`, when the version before runs
    /// again; or `stuck`, when neither did.
    pub outcome: Option<String>,
    /// Why it failed.
    pub error: Option<String>,
}

/// A release newer than the server's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingRelease {
    /// Its version, as 1.4.0.
    pub version: String,
    /// The day it was published.
    pub published: String,
    /// What it is, in a line.
    pub summary: String,
    /// What changed, a line each.
    pub changes: Vec<String>,
    /// Where its notes are in full.
    pub notes: Option<String>,
    /// The oldest version of the Mac and iPhone apps that works with it, if it names one.
    pub apps: Option<String>,
}

/// When the instance's backups are taken, where they go and for how long they are kept
/// (decision 0190).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupSettings {
    /// A backup every 1, 2, 3, 4, 6, 8, 12 or 24 hours; 0 is no schedule.
    pub every_hours: u8,
    /// The hour of the day the schedule counts from, in `time_zone`.
    pub at_hour: u8,
    /// The schedule's time zone, as `America/Toronto`.
    pub time_zone: String,
    /// Older backups are removed, never the newest good one.
    pub keep_days: u16,
    /// Where they go.
    pub place: BackupPlace,
}

/// Where backups go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackupPlace {
    /// The install's own backups folder, on the server's machine.
    Folder,
    /// An S3 bucket.
    S3 {
        /// The bucket.
        bucket: String,
        /// Its region.
        region: String,
        /// The service's address, if it is not AWS.
        endpoint: Option<String>,
        /// The access key's id. Its secret is never sent to an app.
        access_key_id: String,
    },
}

/// One backup the backup service finished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupRun {
    /// Whether a person asked for it, not the schedule.
    pub asked: bool,
    /// The kind of place it went to: `folder` or `s3`.
    pub place: String,
    /// When it began.
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    /// When it ended.
    #[serde(with = "time::serde::rfc3339")]
    pub finished_at: OffsetDateTime,
    /// Whether it was made, checked and found whole.
    pub good: bool,
    /// The backup's name, if one was made.
    pub name: Option<String>,
    /// Its bytes.
    pub bytes: u64,
    /// Why it failed, if it did.
    pub error: Option<String>,
}

/// What the backups' place holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BackupsKept {
    /// The complete backups there.
    pub count: u32,
    /// Their bytes.
    pub bytes: u64,
    /// When they were counted.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The instance's backups, as the console shows them (spec 6.9, decision 0190).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Backups {
    /// When, where and for how long.
    pub settings: BackupSettings,
    /// The server's clock when this was read.
    #[serde(with = "time::serde::rfc3339")]
    pub now: OffsetDateTime,
    /// When a backup was asked for that has not begun.
    #[serde(with = "time::serde::rfc3339::option")]
    pub asked_at: Option<OffsetDateTime>,
    /// When the backup service last looked, if it ever has.
    #[serde(with = "time::serde::rfc3339::option")]
    pub service_seen_at: Option<OffsetDateTime>,
    /// When the backup being taken began, if one is.
    #[serde(with = "time::serde::rfc3339::option")]
    pub running_since: Option<OffsetDateTime>,
    /// What the place holds, once the service has listed it.
    pub kept: Option<BackupsKept>,
    /// Why the place could not be listed or tidied, if it could not.
    pub place_error: Option<String>,
    /// The newest good backup.
    pub last_good: Option<BackupRun>,
    /// The newest backup, good or not.
    pub last: Option<BackupRun>,
}

/// Something about the backups that needs someone (spec 10.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "warning", rename_all = "snake_case")]
pub enum BackupWarning {
    /// The backup service has not looked for five minutes, or ever: nothing is being taken.
    ServiceNotRunning,
    /// No schedule is set.
    NoSchedule,
    /// No good backup has been made.
    NoGoodBackup,
    /// The newest good backup is older than two of the schedule's gaps, or than a day if that
    /// is longer.
    Late {
        /// When it was made.
        #[serde(with = "time::serde::rfc3339")]
        last_good: OffsetDateTime,
    },
    /// The newest backup failed.
    LastFailed {
        /// Why.
        error: String,
    },
    /// The place could not be listed or tidied.
    Place {
        /// Why.
        error: String,
    },
}

impl Backups {
    /// How long the backup service may go without looking before it is taken as stopped.
    const SERVICE_QUIET: time::Duration = time::Duration::minutes(5);

    /// Whether the backup service is running: it looked in the last five minutes.
    #[must_use]
    pub fn service_running(&self) -> bool {
        self.service_seen_at
            .is_some_and(|seen| self.now - seen <= Self::SERVICE_QUIET)
    }

    /// What needs someone, the most pressing first. Empty when backups are being taken on a
    /// schedule and the newest is good and recent.
    #[must_use]
    pub fn warnings(&self) -> Vec<BackupWarning> {
        let mut warnings = Vec::new();
        if !self.service_running() {
            warnings.push(BackupWarning::ServiceNotRunning);
        }
        match &self.last_good {
            None => warnings.push(BackupWarning::NoGoodBackup),
            Some(good) => {
                let gap = time::Duration::hours(i64::from(self.settings.every_hours.max(12)) * 2);
                if self.settings.every_hours != 0 && self.now - good.finished_at > gap {
                    warnings.push(BackupWarning::Late {
                        last_good: good.finished_at,
                    });
                }
            }
        }
        if let Some(last) = self.last.as_ref().filter(|last| !last.good) {
            warnings.push(BackupWarning::LastFailed {
                error: last.error.clone().unwrap_or_default(),
            });
        }
        if let Some(error) = &self.place_error {
            warnings.push(BackupWarning::Place {
                error: error.clone(),
            });
        }
        if self.settings.every_hours == 0 {
            warnings.push(BackupWarning::NoSchedule);
        }
        warnings
    }
}

/// A background job that failed too often and stopped (decision 0026).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParkedJob {
    /// Its id.
    pub id: String,
    /// Its kind.
    pub kind: String,
    /// How many times it was tried.
    pub attempts: u32,
    /// Its last error, if one was recorded.
    pub last_error: Option<String>,
    /// When it was queued.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// A DNS record a mail domain needs, and what its last check found (spec 6.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DnsRecord {
    /// `mx`, `spf`, `dkim` or `dmarc`.
    pub kind: String,
    /// Where it is published, without a final dot.
    pub name: String,
    /// `MX` or `TXT`.
    pub record_type: String,
    /// What to publish.
    pub value: String,
    /// From the last check: `unchecked`, `ok`, `warning`, `missing`, `wrong` or `failed`.
    pub status: String,
    /// What the last check found there.
    pub found: Vec<String>,
    /// Why, when it is not simply ok.
    pub note: Option<String>,
}

/// One of the org's mail domains (spec 6.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailDomainEntry {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// When it was added.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When its records were last checked, if ever.
    #[serde(with = "time::serde::rfc3339::option")]
    pub checked_at: Option<OffsetDateTime>,
    /// When the last check found every record working, if it did.
    #[serde(with = "time::serde::rfc3339::option")]
    pub verified_at: Option<OffsetDateTime>,
    /// Its records: MX, SPF, DKIM and DMARC.
    pub records: Vec<DnsRecord>,
}

/// An external address on one of the org's mail domains (spec 6.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailAddressEntry {
    /// The address, `local@domain`.
    pub address: String,
    /// The mailbox it reaches.
    pub mailbox: String,
    /// For a person's own mailbox, their user id.
    pub user: Option<String>,
    /// For a role mailbox, its internal address, without the `@`.
    pub role_address: Option<String>,
    /// When it was given.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Whether its domain is verified, so that mail can go out from it. A server before 0.8.0
    /// does not say.
    pub verified: bool,
    /// Whether its mailbox's mail goes out from it. A server before 0.8.0 does not say.
    pub sends: bool,
}

/// Who an external address reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressFor<'a> {
    /// A person, by user id: their own mailbox, made if they have none.
    User(&'a str),
    /// A mailbox, by id, such as a role mailbox.
    Mailbox(&'a str),
}

fn text_of(reader: capnp::text::Reader<'_>) -> Result<String> {
    convert::text(reader).map_err(protocol)
}

fn read_domain(d: mail_domain::Reader<'_>) -> Result<MailDomainEntry> {
    let mut records = Vec::new();
    for r in d.get_records()? {
        records.push(DnsRecord {
            kind: text_of(r.get_kind()?)?,
            name: text_of(r.get_name()?)?,
            record_type: text_of(r.get_record_type()?)?,
            value: text_of(r.get_value()?)?,
            status: text_of(r.get_status()?)?,
            found: r
                .get_found()?
                .iter()
                .map(|f| text_of(f?))
                .collect::<Result<_>>()?,
            note: convert::optional_text(r.get_note()?).map_err(protocol)?,
        });
    }
    Ok(MailDomainEntry {
        id: read_id(d.get_id()?)?,
        name: text_of(d.get_name()?)?,
        created_at: time_of(d.get_created_at())?,
        checked_at: optional_time(d.get_checked_at())?,
        verified_at: optional_time(d.get_verified_at())?,
        records,
    })
}

fn read_address(a: mail_address::Reader<'_>) -> Result<MailAddressEntry> {
    Ok(MailAddressEntry {
        address: text_of(a.get_address()?)?,
        mailbox: read_id(a.get_mailbox()?)?,
        user: convert::optional_uuid(a.get_user()?)
            .map_err(protocol)?
            .map(|u| u.to_string()),
        role_address: convert::optional_text(a.get_role_address()?).map_err(protocol)?,
        created_at: time_of(a.get_created_at())?,
        verified: a.get_verified(),
        sends: a.get_sends(),
    })
}

/// The org roles.
pub const ORG_ROLES: [&str; 3] = ["owner", "admin", "auditor"];

fn id(what: &str, value: &str) -> Result<Uuid> {
    Uuid::parse_str(value)
        .map_err(|_| ClientError::NotAllowed(format!("{value:?} is not a {what} id")))
}

fn role(value: &str) -> Result<&str> {
    ORG_ROLES
        .iter()
        .find(|r| **r == value)
        .copied()
        .ok_or_else(|| {
            ClientError::NotAllowed(format!(
                "{value:?} is not an org role: owner, admin or auditor"
            ))
        })
}

fn protocol(error: impl std::fmt::Display) -> ClientError {
    ClientError::Protocol(error.to_string())
}

/// An upgrade as the server sent it.
fn upgrade_run(r: scribant_proto::scribant_capnp::upgrade_run::Reader<'_>) -> Result<UpgradeRun> {
    let some = |at: i64| (at != 0).then(|| time_of(at)).transpose();
    let who = convert::optional_uuid(r.get_asked_by()?).map_err(protocol)?;
    Ok(UpgradeRun {
        asked_by: who.map(|id| id.to_string()),
        asked_at: time_of(r.get_asked_at())?,
        from: convert::text(r.get_from()?).map_err(protocol)?,
        version: convert::text(r.get_version()?).map_err(protocol)?,
        started_at: some(r.get_started_at())?,
        step: convert::optional_text(r.get_step()?).map_err(protocol)?,
        backup_at: some(r.get_backup_at())?,
        away_from: some(r.get_away_from())?,
        finished_at: some(r.get_finished_at())?,
        outcome: convert::optional_text(r.get_outcome()?).map_err(protocol)?,
        error: convert::optional_text(r.get_error()?).map_err(protocol)?,
    })
}

fn time_of(micros: i64) -> Result<OffsetDateTime> {
    convert::from_micros(micros).map_err(protocol)
}

fn read_backup_run(r: scribant_proto::scribant_capnp::backup_run::Reader<'_>) -> Result<BackupRun> {
    Ok(BackupRun {
        asked: r.get_asked(),
        place: convert::text(r.get_place()?).map_err(protocol)?,
        started_at: time_of(r.get_started_at())?,
        finished_at: time_of(r.get_finished_at())?,
        good: r.get_good(),
        name: convert::optional_text(r.get_name()?).map_err(protocol)?,
        bytes: r.get_bytes(),
        error: convert::optional_text(r.get_error()?).map_err(protocol)?,
    })
}

fn optional_time(micros: i64) -> Result<Option<OffsetDateTime>> {
    if micros == 0 {
        Ok(None)
    } else {
        time_of(micros).map(Some)
    }
}

/// Bytes as lower-case hex.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn read_id(data: &[u8]) -> Result<String> {
    convert::uuid(data).map(|u| u.to_string()).map_err(protocol)
}

fn read_device(d: scribant_proto::scribant_capnp::device_info::Reader<'_>) -> Result<DeviceEntry> {
    Ok(DeviceEntry {
        id: read_id(d.get_id()?)?,
        user: read_id(d.get_user()?)?,
        name: convert::text(d.get_name()?).map_err(protocol)?,
        platform: convert::text(d.get_platform()?).map_err(protocol)?,
        key_kind: convert::text(d.get_key_kind()?).map_err(protocol)?,
        state: convert::text(d.get_state()?).map_err(protocol)?,
        added_at: time_of(d.get_added_at())?,
        last_seen_at: optional_time(d.get_last_seen_at())?,
        revoked_at: optional_time(d.get_revoked_at())?,
    })
}

impl Account {
    /// Adds a person and issues their first enrolment code (spec 10.3).
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user may not,
    /// or the name is not valid.
    pub async fn invite(&self, name: &str) -> Result<Invited> {
        let name = name.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.invite_request();
                request.get().set_name(name.as_str());
                let response = request.send().promise.await?;
                let r = response.get()?;
                Ok(Invited {
                    user: read_id(r.get_user()?)?,
                    code: convert::text(r.get_code()?).map_err(protocol)?,
                    expires_at: time_of(r.get_expires_at())?,
                })
            })
            .await
    }

    /// Issues a new enrolment code for `user`, withdrawing any unused one (spec 2.3).
    ///
    /// # Errors
    /// As [`Account::invite`], or if `user` is not a user id.
    pub async fn issue_code(&self, user: &str) -> Result<Code> {
        let user = id("user", user)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.issue_code_request();
                request.get().set_user(user.as_bytes());
                let response = request.send().promise.await?;
                let r = response.get()?;
                Ok(Code {
                    code: convert::text(r.get_code()?).map_err(protocol)?,
                    expires_at: time_of(r.get_expires_at())?,
                })
            })
            .await
    }

    /// Everyone who holds an org role.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn org_roles(&self) -> Result<Vec<RoleHolder>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.org_roles_request().send().promise.await?;
                let mut holders = Vec::new();
                for h in response.get()?.get_holders()? {
                    holders.push(RoleHolder {
                        user: read_id(h.get_user()?)?,
                        role: convert::text(h.get_role()?).map_err(protocol)?,
                    });
                }
                Ok(holders)
            })
            .await
    }

    /// Disables `user`, revoking all their devices, or enables them again (spec 10.3).
    ///
    /// # Errors
    /// As [`Account::issue_code`].
    pub async fn set_person_active(&self, user: &str, active: bool) -> Result<()> {
        let user = id("user", user)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.set_active_request();
                request.get().set_user(user.as_bytes());
                request.get().set_active(active);
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Gives `user` an org role, or takes it away.
    ///
    /// # Errors
    /// As [`Account::issue_code`], or if `role` is not an org role.
    pub async fn set_org_role(&self, user: &str, role_name: &str, held: bool) -> Result<()> {
        let user = id("user", user)?;
        let role_name = role(role_name)?.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                if held {
                    let mut request = admin.assign_org_role_request();
                    request.get().set_user(user.as_bytes());
                    request.get().set_role(role_name.as_str());
                    request.send().promise.await?;
                } else {
                    let mut request = admin.remove_org_role_request();
                    request.get().set_user(user.as_bytes());
                    request.get().set_role(role_name.as_str());
                    request.send().promise.await?;
                }
                Ok(())
            })
            .await
    }

    /// A person's devices, oldest first; without `user`, this user's own.
    ///
    /// # Errors
    /// As [`Account::issue_code`].
    pub async fn devices(&self, user: Option<&str>) -> Result<Vec<DeviceEntry>> {
        let user = user.map(|u| id("user", u)).transpose()?;
        self.handle
            .call_async(move |shared| async move {
                let devices = shared
                    .session_online()?
                    .devices_request()
                    .send()
                    .pipeline
                    .get_devices();
                let mut request = devices.list_request();
                if let Some(user) = user {
                    request.get().set_user(user.as_bytes());
                }
                let response = request.send().promise.await?;
                response
                    .get()?
                    .get_devices()?
                    .iter()
                    .map(read_device)
                    .collect()
            })
            .await
    }

    /// Every device of the org, by its person and then oldest first, revoked ones too: the
    /// console's Devices (spec 10.1). For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn all_devices(&self) -> Result<Vec<DeviceEntry>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.all_devices_request().send().promise.await?;
                response
                    .get()?
                    .get_devices()?
                    .iter()
                    .map(read_device)
                    .collect()
            })
            .await
    }

    /// Everyone in the org, by name, as the console's People lists them (spec 10.1). For
    /// Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn people(&self) -> Result<Vec<ConsolePerson>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.people_request().send().promise.await?;
                let mut people = Vec::new();
                for p in response.get()?.get_people()? {
                    let mut roles = Vec::new();
                    for role in p.get_roles()? {
                        roles.push(convert::text(role?).map_err(protocol)?);
                    }
                    let mut groups = Vec::new();
                    for group in p.get_groups()? {
                        groups.push(read_id(group?)?);
                    }
                    let issued_at = optional_time(p.get_code_issued_at())?;
                    let expires_at = optional_time(p.get_code_expires_at())?;
                    people.push(ConsolePerson {
                        id: read_id(p.get_id()?)?,
                        name: convert::text(p.get_name()?).map_err(protocol)?,
                        active: p.get_active(),
                        added_at: time_of(p.get_added_at())?,
                        roles,
                        groups,
                        devices: p.get_devices(),
                        enrolled: p.get_enrolled(),
                        last_seen_at: optional_time(p.get_last_seen_at())?,
                        code: issued_at.zip(expires_at).map(|(issued_at, expires_at)| {
                            PendingCode {
                                issued_at,
                                expires_at,
                            }
                        }),
                    });
                }
                Ok(people)
            })
            .await
    }

    /// Every space of the org, by name, as the console's Spaces lists them (spec 10.1): also
    /// those this person could not open. For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn console_spaces(&self) -> Result<Vec<ConsoleSpace>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.spaces_request().send().promise.await?;
                let mut spaces = Vec::new();
                for s in response.get()?.get_spaces()? {
                    let mut managers = Vec::new();
                    for manager in s.get_managers()? {
                        managers.push(read_id(manager?)?);
                    }
                    let description = convert::text(s.get_description()?).map_err(protocol)?;
                    spaces.push(ConsoleSpace {
                        id: read_id(s.get_id()?)?,
                        name: convert::text(s.get_name()?).map_err(protocol)?,
                        description: (!description.is_empty()).then_some(description),
                        open: s.get_open(),
                        home: s.get_home(),
                        archived: s.get_archived(),
                        created_at: time_of(s.get_created_at())?,
                        managers,
                        people: s.get_people(),
                        items: s.get_items(),
                        bytes: s.get_bytes(),
                        changed_at: time_of(s.get_changed_at())?,
                    });
                }
                Ok(spaces)
            })
            .await
    }

    /// The org's health in numbers (spec 10.1): its waiting jobs, what it stores, and how far
    /// the search index has got. For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn health(&self) -> Result<Health> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.health_request().send().promise.await?;
                let h = response.get()?;
                let mut jobs = Vec::new();
                for j in h.get_jobs()? {
                    jobs.push(JobBacklog {
                        kind: convert::text(j.get_kind()?).map_err(protocol)?,
                        waiting: j.get_waiting(),
                        oldest_due_at: time_of(j.get_oldest_due_at())?,
                    });
                }
                Ok(Health {
                    jobs,
                    contents: h.get_contents(),
                    content_bytes: h.get_content_bytes(),
                    database_bytes: h.get_database_bytes(),
                    indexed: h.get_indexed(),
                    index_head: h.get_index_head(),
                })
            })
            .await
    }

    /// Withdraws `user`'s unused enrolment codes: an invitation sent to the wrong place, or a
    /// recovery code no longer wanted (spec 10.3). Says whether there was one.
    ///
    /// # Errors
    /// As [`Account::issue_code`].
    pub async fn withdraw_code(&self, user: &str) -> Result<bool> {
        let user = id("user", user)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.withdraw_code_request();
                request.get().set_user(user.as_bytes());
                Ok(request.send().promise.await?.get()?.get_withdrawn())
            })
            .await
    }

    /// A code with which this user enrols another device of theirs, offered by this one (spec
    /// 5.3, decision 0136). It works once and for ten minutes; no Owner or Admin is needed.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if this user or device
    /// may no longer.
    pub async fn offer_device(&self) -> Result<Code> {
        self.handle
            .call_async(move |shared| async move {
                let devices = shared
                    .session_online()?
                    .devices_request()
                    .send()
                    .pipeline
                    .get_devices();
                let response = devices.offer_request().send().promise.await?;
                let r = response.get()?;
                Ok(Code {
                    code: convert::text(r.get_code()?).map_err(protocol)?,
                    expires_at: time_of(r.get_expires_at())?,
                })
            })
            .await
    }

    /// The link that gives a new device this org's address, its key's fingerprint and `code`
    /// (spec 5.3, 10.3, decision 0136): shown as a QR code for another device of this user's
    /// to scan, or sent with an invitation, where opening it opens the app filled in.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if `code` is not an enrolment code, or the account's
    /// address cannot go in a link.
    pub async fn enrolment_link(&self, code: &str) -> Result<EnrolmentLink> {
        let code = EnrolmentCode::parse(code)
            .map_err(|_| ClientError::NotAllowed("not an enrolment code".into()))?;
        self.handle
            .call(move |shared| {
                let record = shared.record()?;
                let address = if record.port == 443 {
                    record.host.clone()
                } else {
                    format!("{}:{}", record.host, record.port)
                };
                EnrolmentLink::new(&address, record.org_key()?.fingerprint(), code).map_err(|_| {
                    ClientError::NotAllowed(format!("{address:?} cannot go in a link"))
                })
            })
            .await
    }

    /// Revokes a device: it never signs in again, and its sessions end (spec 5.3).
    ///
    /// # Errors
    /// As [`Account::invite`], or if `device` is not a device id.
    pub async fn revoke_device(&self, device: &str) -> Result<()> {
        let device = id("device", device)?;
        self.handle
            .call_async(move |shared| async move {
                let devices = shared
                    .session_online()?
                    .devices_request()
                    .send()
                    .pipeline
                    .get_devices();
                let mut request = devices.revoke_request();
                request.get().set_device(device.as_bytes());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Gives the server this device's push token, as Apple's lower-case hex, for
    /// `environment`, `production` or `development`; an empty token forgets it (decision
    /// 0144).
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the token is not one.
    pub async fn register_push(&self, token: &str, environment: &str) -> Result<()> {
        let (token, environment) = (token.to_owned(), environment.to_owned());
        self.handle
            .call_async(move |shared| async move {
                let devices = shared
                    .session_online()?
                    .devices_request()
                    .send()
                    .pipeline
                    .get_devices();
                let mut request = devices.register_push_request();
                request.get().set_token(token.as_str());
                request.get().set_environment(environment.as_str());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Whether the org sends mobile push (spec 10.2).
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn mobile_push(&self) -> Result<bool> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.mobile_push_request().send().promise.await?;
                Ok(response.get()?.get_on())
            })
            .await
    }

    /// Turns mobile push on or off for the org (spec 10.2, decision 0144). Needs an Owner or
    /// Admin.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn set_mobile_push(&self, on: bool) -> Result<()> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.set_mobile_push_request();
                request.get().set_on(on);
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Makes a person or group a Manager of a space (spec 4.11, 10.1). An Owner or Admin may
    /// for a space they cannot open, and then never themselves or a group they are in.
    ///
    /// # Errors
    /// As [`Account::invite`], or if they are its Manager already or the space is archived.
    pub async fn appoint_manager(&self, space: &str, principal: &str) -> Result<()> {
        let (space, principal) = (id("space", space)?, id("principal", principal)?);
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.appoint_manager_request();
                request.get().set_space(space.as_bytes());
                request.get().set_principal(principal.as_bytes());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Takes the Manager role on a space from a person or group (spec 10.1).
    ///
    /// # Errors
    /// As [`Account::invite`], or if they are not its Manager or the space is archived.
    pub async fn dismiss_manager(&self, space: &str, principal: &str) -> Result<()> {
        let (space, principal) = (id("space", space)?, id("principal", principal)?);
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.dismiss_manager_request();
                request.get().set_space(space.as_bytes());
                request.get().set_principal(principal.as_bytes());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Archives a space, or brings it back (spec 10.1): archived, it and everything in it
    /// can be read and not changed. For Owners and Admins here; a space's Managers may too.
    ///
    /// # Errors
    /// As [`Account::invite`], or if it is the org's home.
    pub async fn archive_space(&self, space: &str, archived: bool) -> Result<()> {
        let space = id("space", space)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.archive_space_request();
                request.get().set_space(space.as_bytes());
                request.get().set_archived(archived);
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Offboards someone (spec 10.3): disables them and revokes their devices. With a
    /// successor, who becomes the owner of what they owned in the org's spaces and takes up
    /// their claims in role mailboxes; with `hand_over` too, the successor reads their
    /// personal mailbox and views their My files. For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`], or if they are the last active Owner, or the successor is not
    /// an active person.
    pub async fn offboard(
        &self,
        person: &str,
        successor: Option<&str>,
        hand_over: bool,
    ) -> Result<Offboarded> {
        let person = id("person", person)?;
        let successor = successor.map(|s| id("person", s)).transpose()?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.offboard_request();
                request.get().set_person(person.as_bytes());
                if let Some(successor) = successor {
                    request.get().set_successor(successor.as_bytes());
                }
                request.get().set_hand_over(hand_over);
                let response = request.send().promise.await?;
                let r = response.get()?;
                Ok(Offboarded {
                    reowned: r.get_reowned(),
                    claims_handed: r.get_claims_handed(),
                    claims_released: r.get_claims_released(),
                })
            })
            .await
    }

    /// Asks for emergency access to an object (spec 4.11): Viewer on it for `hours`, 24 if
    /// none is given and 168 at most, with the reason. It opens at once, or waits for a
    /// second Owner or Admin where the org asks for one. For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`], or if the object takes no grants, or the reason or hours are
    /// out of range.
    pub async fn request_emergency(
        &self,
        object: &str,
        reason: &str,
        hours: Option<u32>,
    ) -> Result<EmergencyRequest> {
        let object = id("object", object)?;
        let reason = reason.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.request_emergency_request();
                request.get().set_object(object.as_bytes());
                request.get().set_reason(reason.as_str());
                request.get().set_hours(hours.unwrap_or(0));
                let response = request.send().promise.await?;
                read_emergency(response.get()?.get_request()?)
            })
            .await
    }

    /// Approves or refuses a request for emergency access that waits (spec 4.11). For an
    /// Owner or Admin other than the one who asked.
    ///
    /// # Errors
    /// As [`Account::invite`], or if it no longer waits.
    pub async fn decide_emergency(&self, request: &str, approve: bool) -> Result<EmergencyRequest> {
        let asked = id("request", request)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.decide_emergency_request();
                request.get().set_request(asked.as_bytes());
                request.get().set_approve(approve);
                let response = request.send().promise.await?;
                read_emergency(response.get()?.get_request()?)
            })
            .await
    }

    /// Takes back a request for emergency access that waits, or closes open access now (spec
    /// 4.11). For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`], or if it is over already.
    pub async fn end_emergency(&self, request: &str) -> Result<EmergencyRequest> {
        let asked = id("request", request)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.end_emergency_request();
                request.get().set_request(asked.as_bytes());
                let response = request.send().promise.await?;
                read_emergency(response.get()?.get_request()?)
            })
            .await
    }

    /// The org's requests for emergency access, newest first (spec 10.1). For Owners and
    /// Admins.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn emergency_requests(&self) -> Result<Vec<EmergencyRequest>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.emergency_requests_request().send().promise.await?;
                let mut requests = Vec::new();
                for r in response.get()?.get_requests()? {
                    requests.push(read_emergency(r)?);
                }
                Ok(requests)
            })
            .await
    }

    /// A page of the org's audit log, newest first (spec 6.12, 10.1). For Owners, Admins and
    /// Auditors.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn audit_log(&self, query: AuditQuery) -> Result<Vec<AuditEntry>> {
        let actor = query
            .actor
            .as_deref()
            .map(|a| id("person", a))
            .transpose()?;
        let object = query
            .object
            .as_deref()
            .map(|o| id("object", o))
            .transpose()?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.audit_log_request();
                let mut q = request.get().init_query();
                q.set_before(query.before.unwrap_or(0));
                q.set_limit(query.limit);
                if let Some(actor) = actor {
                    q.set_actor(actor.as_bytes());
                }
                q.set_action(query.action.as_deref().unwrap_or_default());
                if let Some(object) = object {
                    q.set_object(object.as_bytes());
                }
                q.set_from(query.from.map_or(0, convert::micros));
                q.set_to(query.to.map_or(0, convert::micros));
                q.set_text(query.text.as_deref().unwrap_or_default());
                q.set_export(query.export);
                let response = request.send().promise.await?;
                let mut entries = Vec::new();
                for e in response.get()?.get_entries()? {
                    let some = |data: &[u8]| -> Result<Option<String>> {
                        if data.is_empty() {
                            Ok(None)
                        } else {
                            read_id(data).map(Some)
                        }
                    };
                    let details = convert::text(e.get_details()?).map_err(protocol)?;
                    entries.push(AuditEntry {
                        seq: e.get_seq(),
                        at: time_of(e.get_at())?,
                        actor: some(e.get_actor()?)?,
                        action: convert::text(e.get_action()?).map_err(protocol)?,
                        object: some(e.get_object()?)?,
                        details: serde_json::from_str(&details).map_err(protocol)?,
                        hash: hex(e.get_hash()?),
                    });
                }
                Ok(entries)
            })
            .await
    }

    /// Has the server walk the org's audit chain (spec 6.12): how many rows it has, the
    /// newest one's hash, and the first row that does not hold, if one does not. For Owners,
    /// Admins and Auditors.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn audit_chain(&self) -> Result<AuditChain> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.audit_chain_request().send().promise.await?;
                let r = response.get()?;
                let head = r.get_head()?;
                Ok(AuditChain {
                    rows: r.get_rows(),
                    head: (!head.is_empty()).then(|| hex(head)),
                    broken_at: Some(r.get_broken_at()).filter(|b| *b > 0),
                })
            })
            .await
    }

    /// Approves a device that waits (spec 5.3, 10.2): it may then sign in. For Owners and
    /// Admins. Turning one down is [`Account::revoke_device`].
    ///
    /// # Errors
    /// As [`Account::invite`], or if the device was turned down or revoked.
    pub async fn approve_device(&self, device: &str) -> Result<()> {
        let device = id("device", device)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.approve_device_request();
                request.get().set_device(device.as_bytes());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// The org's policies, with who last changed each (spec 10.2). For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn policies(&self) -> Result<Policies> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.policies_request().send().promise.await?;
                let p = response.get()?.get_policies()?;
                let mut changed = Vec::new();
                for c in p.get_changed()? {
                    changed.push(PolicyChanged {
                        policy: convert::text(c.get_policy()?).map_err(protocol)?,
                        by: read_id(c.get_by()?)?,
                        at: time_of(c.get_at())?,
                    });
                }
                Ok(Policies {
                    device_approval: p.get_device_approval(),
                    software_keys: p.get_software_keys(),
                    max_devices: Some(p.get_max_devices()).filter(|most| *most != 0),
                    space_creation: convert::text(p.get_space_creation()?).map_err(protocol)?,
                    external_mail: convert::text(p.get_external_mail()?).map_err(protocol)?,
                    external_previews: p.get_external_previews(),
                    mail_receipts: p.get_mail_receipts(),
                    emergency_approval: p.get_emergency_approval(),
                    mobile_push: p.get_mobile_push(),
                    trash_days: p.get_trash_days(),
                    wipe_days: Some(p.get_wipe_days()).filter(|days| *days != 0),
                    started_hidden: p.get_started_hidden(),
                    changed,
                })
            })
            .await
    }

    /// Sets a policy (spec 10.2). Needs an Owner or Admin; the server records who did.
    ///
    /// # Errors
    /// As [`Account::invite`], or if the value is not one the policy takes.
    pub async fn set_policy(&self, policy: PolicyValue) -> Result<()> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.set_policy_request();
                let mut value = request.get().init_policy();
                match &policy {
                    PolicyValue::DeviceApproval(on) => value.set_device_approval(*on),
                    PolicyValue::SoftwareKeys(on) => value.set_software_keys(*on),
                    PolicyValue::MaxDevices(most) => value.set_max_devices(most.unwrap_or(0)),
                    PolicyValue::SpaceCreation(who) => value.set_space_creation(who.as_str()),
                    PolicyValue::ExternalMail(who) => value.set_external_mail(who.as_str()),
                    PolicyValue::ExternalPreviews(on) => value.set_external_previews(*on),
                    PolicyValue::MailReceipts(on) => value.set_mail_receipts(*on),
                    PolicyValue::EmergencyApproval(on) => value.set_emergency_approval(*on),
                    PolicyValue::MobilePush(on) => value.set_mobile_push(*on),
                    PolicyValue::TrashDays(days) => value.set_trash_days(*days),
                    PolicyValue::WipeDays(days) => value.set_wipe_days(days.unwrap_or(0)),
                    PolicyValue::StartedHidden(hidden) => value.set_started_hidden(*hidden),
                }
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Creates a group, and returns its id.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn create_group(&self, name: &str) -> Result<String> {
        let name = name.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.create_group_request();
                request.get().set_name(name.as_str());
                let response = request.send().promise.await?;
                read_id(response.get()?.get_group()?)
            })
            .await
    }

    /// A group's direct members: people and groups.
    ///
    /// # Errors
    /// As [`Account::invite`], or if `group` is not a group id.
    pub async fn group_members(&self, group: &str) -> Result<Vec<String>> {
        let group = id("group", group)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.group_members_request();
                request.get().set_group(group.as_bytes());
                let response = request.send().promise.await?;
                response
                    .get()?
                    .get_members()?
                    .iter()
                    .map(|m| read_id(m?))
                    .collect()
            })
            .await
    }

    /// Adds a person or a group to `group`, or takes them out.
    ///
    /// # Errors
    /// As [`Account::group_members`], or if `member` is not an id.
    pub async fn set_group_member(&self, group: &str, member: &str, member_of: bool) -> Result<()> {
        let group = id("group", group)?;
        let member = id("member", member)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                if member_of {
                    let mut request = admin.add_to_group_request();
                    request.get().set_group(group.as_bytes());
                    request.get().set_member(member.as_bytes());
                    request.send().promise.await?;
                } else {
                    let mut request = admin.remove_from_group_request();
                    request.get().set_group(group.as_bytes());
                    request.get().set_member(member.as_bytes());
                    request.send().promise.await?;
                }
                Ok(())
            })
            .await
    }

    /// The server's version, and the release that waits for it. For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn server_version(&self) -> Result<ServerVersion> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.server_version_request().send().promise.await?;
                let r = response.get()?;
                let waiting = if r.get_has_waiting() {
                    let w = r.get_waiting()?;
                    let mut changes = Vec::new();
                    for change in w.get_changes()? {
                        changes.push(convert::text(change?).map_err(protocol)?);
                    }
                    Some(WaitingRelease {
                        version: convert::text(w.get_version()?).map_err(protocol)?,
                        published: convert::text(w.get_published()?).map_err(protocol)?,
                        summary: convert::text(w.get_summary()?).map_err(protocol)?,
                        changes,
                        notes: convert::optional_text(w.get_notes()?).map_err(protocol)?,
                        apps: convert::optional_text(w.get_apps()?).map_err(protocol)?,
                    })
                } else {
                    None
                };
                Ok(ServerVersion {
                    version: convert::text(r.get_version()?).map_err(protocol)?,
                    waiting,
                    read_at: match r.get_read_at() {
                        0 => None,
                        at => Some(time_of(at)?),
                    },
                    can_upgrade: r.get_can_upgrade(),
                    upgrade: if r.get_has_upgrade() {
                        Some(upgrade_run(r.get_upgrade()?)?)
                    } else {
                        None
                    },
                })
            })
            .await
    }

    /// Changes the org's name, which everyone sees (spec 10.1). For Owners.
    ///
    /// # Errors
    /// As [`Account::invite`], or if the name is empty or too long.
    pub async fn rename_org(&self, name: &str) -> Result<()> {
        let name = name.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.rename_org_request();
                request.get().set_name(name.as_str());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Has the server upgraded to `version`, the release someone read about. For Owners, on a
    /// server whose helper runs (decision 0200). [`Account::server_version`] says how it goes.
    ///
    /// # Errors
    /// As [`Account::invite`]; or if the helper does not run, the version is not waiting, or
    /// an upgrade is under way.
    pub async fn upgrade_server(&self, version: &str) -> Result<()> {
        let version = version.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.upgrade_server_request();
                request.get().set_version(version.as_str());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// The instance's backups: their settings, the newest ones, and what the backup service
    /// last saw (decision 0190). For Owners and Admins.
    ///
    /// # Errors
    /// As [`Account::invite`]; and if this instance's backups are not set from the console.
    pub async fn backups(&self) -> Result<Backups> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.backups_request().send().promise.await?;
                let r = response.get()?.get_status()?;
                let s = r.get_settings()?;
                let text = |field: capnp::Result<capnp::text::Reader<'_>>| -> Result<String> {
                    convert::text(field?).map_err(protocol)
                };
                let place = if text(s.get_place())? == "s3" {
                    BackupPlace::S3 {
                        bucket: text(s.get_bucket())?,
                        region: text(s.get_region())?,
                        endpoint: Some(text(s.get_endpoint())?).filter(|e| !e.is_empty()),
                        access_key_id: text(s.get_access_key_id())?,
                    }
                } else {
                    BackupPlace::Folder
                };
                let kept = if r.get_has_kept() {
                    Some(BackupsKept {
                        count: r.get_kept_count(),
                        bytes: r.get_kept_bytes(),
                        at: time_of(r.get_kept_at())?,
                    })
                } else {
                    None
                };
                Ok(Backups {
                    settings: BackupSettings {
                        every_hours: s.get_every_hours(),
                        at_hour: s.get_at_hour(),
                        time_zone: text(s.get_time_zone())?,
                        keep_days: s.get_keep_days(),
                        place,
                    },
                    now: time_of(r.get_now())?,
                    asked_at: optional_time(r.get_asked_at())?,
                    service_seen_at: optional_time(r.get_service_seen_at())?,
                    running_since: optional_time(r.get_running_since())?,
                    kept,
                    place_error: Some(text(r.get_place_error())?).filter(|e| !e.is_empty()),
                    last_good: if r.get_has_last_good() {
                        Some(read_backup_run(r.get_last_good()?)?)
                    } else {
                        None
                    },
                    last: if r.get_has_last() {
                        Some(read_backup_run(r.get_last()?)?)
                    } else {
                        None
                    },
                })
            })
            .await
    }

    /// Sets when the instance's backups are taken, where they go and for how long they are
    /// kept. `secret` is a bucket's secret access key; without one the server keeps the one
    /// it has, which it does only while the bucket's service and key id stay the same.
    ///
    /// # Errors
    /// As [`Account::invite`]; and if the settings are not ones.
    pub async fn set_backups(
        &self,
        settings: BackupSettings,
        secret: Option<String>,
    ) -> Result<()> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.set_backups_request();
                let mut params = request.get();
                params.set_secret(secret.as_deref().unwrap_or_default());
                let mut b = params.init_settings();
                b.set_every_hours(settings.every_hours);
                b.set_at_hour(settings.at_hour);
                b.set_time_zone(settings.time_zone.as_str());
                b.set_keep_days(settings.keep_days);
                match &settings.place {
                    BackupPlace::Folder => b.set_place("folder"),
                    BackupPlace::S3 {
                        bucket,
                        region,
                        endpoint,
                        access_key_id,
                    } => {
                        b.set_place("s3");
                        b.set_bucket(bucket.as_str());
                        b.set_region(region.as_str());
                        b.set_endpoint(endpoint.as_deref().unwrap_or_default());
                        b.set_access_key_id(access_key_id.as_str());
                    }
                }
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Asks the backup service for a backup now. [`Account::backups`] says when it began and
    /// how it ended.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn back_up_now(&self) -> Result<()> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                admin.back_up_now_request().send().promise.await?;
                Ok(())
            })
            .await
    }

    /// The org's parked jobs.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn parked_jobs(&self) -> Result<Vec<ParkedJob>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.parked_jobs_request().send().promise.await?;
                let mut jobs = Vec::new();
                for j in response.get()?.get_jobs()? {
                    jobs.push(ParkedJob {
                        id: read_id(j.get_id()?)?,
                        kind: convert::text(j.get_kind()?).map_err(protocol)?,
                        attempts: j.get_attempts(),
                        last_error: convert::optional_text(j.get_last_error()?)
                            .map_err(protocol)?,
                        created_at: time_of(j.get_created_at())?,
                    });
                }
                Ok(jobs)
            })
            .await
    }

    /// Runs a parked job again from its first attempt.
    ///
    /// # Errors
    /// As [`Account::invite`], or if `job` is not a job id.
    pub async fn retry_job(&self, job: &str) -> Result<()> {
        let job = id("job", job)?;
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.retry_job_request();
                request.get().set_id(job.as_bytes());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Adds a mail domain, with a new DKIM key, and returns the records it needs (spec 6.8).
    ///
    /// # Errors
    /// As [`Account::invite`]: also if the name is not a domain, or is in use on the instance.
    pub async fn add_mail_domain(&self, name: &str) -> Result<MailDomainEntry> {
        let name = name.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.add_mail_domain_request();
                request.get().set_name(name.as_str());
                let response = request.send().promise.await?;
                read_domain(response.get()?.get_domain()?)
            })
            .await
    }

    /// The org's mail domains, by name, with their records and last checks.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn mail_domains(&self) -> Result<Vec<MailDomainEntry>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.mail_domains_request().send().promise.await?;
                response
                    .get()?
                    .get_domains()?
                    .iter()
                    .map(read_domain)
                    .collect()
            })
            .await
    }

    /// Checks a mail domain's records in DNS, and returns what was found.
    ///
    /// # Errors
    /// As [`Account::invite`]: also if the org has no such domain.
    pub async fn check_mail_domain(&self, name: &str) -> Result<MailDomainEntry> {
        let name = name.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.check_mail_domain_request();
                request.get().set_name(name.as_str());
                let response = request.send().promise.await?;
                read_domain(response.get()?.get_domain()?)
            })
            .await
    }

    /// Removes a mail domain. Refused while any address is on it.
    ///
    /// # Errors
    /// As [`Account::check_mail_domain`]: also if addresses are on it.
    pub async fn remove_mail_domain(&self, name: &str) -> Result<()> {
        let name = name.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.remove_mail_domain_request();
                request.get().set_name(name.as_str());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }

    /// Gives a person or a mailbox the external address `address`, on one of the org's
    /// domains.
    ///
    /// # Errors
    /// As [`Account::invite`]: also if an id is not one, the address is not valid or is taken,
    /// or its domain is not the org's.
    pub async fn add_mail_address(
        &self,
        address: &str,
        target: AddressFor<'_>,
    ) -> Result<MailAddressEntry> {
        let address = address.to_owned();
        let (user, mailbox) = match target {
            AddressFor::User(u) => (Some(id("user", u)?), None),
            AddressFor::Mailbox(m) => (None, Some(id("mailbox", m)?)),
        };
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.add_mail_address_request();
                request.get().set_address(address.as_str());
                let mut target = request.get().init_target();
                match (user, mailbox) {
                    (Some(user), _) => target.set_user(user.as_bytes()),
                    (None, Some(mailbox)) => target.set_mailbox(mailbox.as_bytes()),
                    (None, None) => {}
                }
                let response = request.send().promise.await?;
                read_address(response.get()?.get_added()?)
            })
            .await
    }

    /// The org's external addresses, by domain and local part.
    ///
    /// # Errors
    /// As [`Account::invite`].
    pub async fn mail_addresses(&self) -> Result<Vec<MailAddressEntry>> {
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let response = admin.mail_addresses_request().send().promise.await?;
                response
                    .get()?
                    .get_addresses()?
                    .iter()
                    .map(read_address)
                    .collect()
            })
            .await
    }

    /// Chooses an external address as the one its mailbox's mail goes out from.
    ///
    /// # Errors
    /// As [`Account::invite`]: also if the org has no such address, or its domain is not
    /// verified.
    pub async fn send_mail_from(&self, address: &str) -> Result<MailAddressEntry> {
        let address = address.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.send_mail_from_request();
                request.get().set_address(address.as_str());
                let response = request.send().promise.await?;
                read_address(response.get()?.get_chosen()?)
            })
            .await
    }

    /// Takes an external address away. Its mailbox stays.
    ///
    /// # Errors
    /// As [`Account::invite`]: also if the org has no such address.
    pub async fn remove_mail_address(&self, address: &str) -> Result<()> {
        let address = address.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let admin = shared
                    .session_online()?
                    .admin_request()
                    .send()
                    .pipeline
                    .get_admin();
                let mut request = admin.remove_mail_address_request();
                request.get().set_address(address.as_str());
                request.send().promise.await?;
                Ok(())
            })
            .await
    }
}
