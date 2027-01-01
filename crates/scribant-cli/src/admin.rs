//! `scribant admin`: an org's admin tasks from the CLI's enrolled device (spec 10.1, decision
//! 0042). The device must belong to an Owner or Admin; the server checks each task.
//!
//! People, groups and spaces are named by id, or by name when the name is unique; role
//! mailboxes by their address, with or without the `@`; mail domains and external addresses by
//! name. Every command prints plain text, or JSON with `--json`.

use std::fmt::Write as _;

use anyhow::{Context as _, bail};
use clap::{Args, Subcommand};
use scribant_client_core::Account;
use scribant_client_core::admin::{
    AddressFor, AuditQuery, BackupPlace, BackupWarning, MailDomainEntry,
};
use scribant_client_core::view::{DirectoryView, MailboxView};
use serde::Serialize;
use serde_json::json;

use crate::device::{self, Device};

/// The Manager role: every verb, including sharing (spec 4.5).
const MANAGER: &str = "coldline.manager";
const SPACE: &str = "coldline.space";
/// The Mail app, which makes and changes role mailboxes (decision 0066).
const MAIL: &str = "coldline.mail";

#[derive(Args, Debug)]
pub(crate) struct AdminArgs {
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand, Debug)]
enum Task {
    /// Everyone in the org: whether they are active, invited or disabled, their org roles,
    /// their devices and when they were last seen.
    People,
    /// Adds a person and prints their enrolment code, valid 72 hours.
    Invite {
        /// Their name.
        name: String,
    },
    /// Issues a new enrolment code for a person, for another device or to recover their
    /// account. Any unused earlier code stops working.
    Code {
        /// The person, by id or name.
        person: String,
    },
    /// Withdraws a person's unused enrolment code: an invitation sent to the wrong place, or a
    /// recovery code no longer wanted, stops working.
    Withdraw {
        /// The person, by id or name.
        person: String,
    },
    /// Disables a person: every device of theirs is revoked, and they can do nothing.
    Disable {
        /// The person, by id or name.
        person: String,
    },
    /// Enables a disabled person again. Each of their devices then enrols again, with a code.
    Enable {
        /// The person, by id or name.
        person: String,
    },
    /// Gives or takes away an org role: owner, admin or auditor. Only Owners may.
    #[command(subcommand)]
    Role(RoleTask),
    /// Devices, by person: everyone's, or one person's.
    Devices {
        /// The person, by id or name.
        person: Option<String>,
    },
    /// Approves a device that waits, where the org approves each new device: it may then sign
    /// in. `revoke` turns one down.
    Approve {
        /// The device's id, as `devices` lists it.
        device: String,
    },
    /// Revokes a device: it never signs in again, and its sessions end.
    Revoke {
        /// The device's id, as `devices` lists it.
        device: String,
    },
    /// The org's groups.
    Groups,
    /// Creates a group, or changes a group's members.
    #[command(subcommand)]
    Group(GroupTask),
    /// The spaces this person can see.
    Spaces {
        /// Every space of the org, with its Managers, how many people it reaches, its size and
        /// when it last changed. For Owners and Admins, who are shown nothing that is in one.
        #[arg(long)]
        all: bool,
    },
    /// Creates a space, changes its Managers, archives it or brings it back.
    #[command(subcommand)]
    Space(SpaceTask),
    /// The org's role mailboxes, with the group that reads each.
    Mailboxes,
    /// Makes or changes a role mailbox.
    #[command(subcommand)]
    Mailbox(MailboxTask),
    /// The org's mail domains: adds one and prints the DNS records it needs, and checks them.
    #[command(subcommand)]
    Domain(DomainTask),
    /// External addresses on the org's mail domains, for people and role mailboxes.
    #[command(subcommand)]
    Address(AddressTask),
    /// Changes the org's name, which everyone sees in every app. For Owners. The space named
    /// for the org, which holds #home, takes the new name too.
    Rename {
        /// The new name.
        name: String,
    },
    /// The server's version, and the release that waits for it, if its feed names one
    /// (decision 0189), and how the last upgrade asked for from Admin went.
    Version,
    /// Has the server upgraded to the release that waits. For Owners, on a server that lets
    /// them (decision 0200). `version` says how it goes.
    Upgrade {
        /// The release to upgrade to, as `version` names it.
        #[arg(long)]
        to: String,
    },
    /// The org's health in numbers: its jobs that wait, how far the search index is behind,
    /// and what it stores. `version`, `backups` and `jobs` say the rest.
    Health,
    /// The org's audit log: reads it, exports it, and checks its chain. For Owners, Admins
    /// and Auditors.
    #[command(subcommand)]
    Audit(AuditTask),
    /// Emergency access: an Owner or Admin sees one object for a time, with a reason that
    /// everyone who should know is told.
    #[command(subcommand)]
    Emergency(EmergencyTask),
    /// Offboards someone who leaves: disables them and signs out their devices. Their
    /// content stays.
    Offboard {
        /// Who leaves.
        person: String,
        /// Who takes over: they become the owner of what the leaver owned in the org's
        /// spaces, but for what the leaver said, and take up the mail the leaver had claimed
        /// in role mailboxes they read.
        #[arg(long)]
        successor: Option<String>,
        /// The successor also reads the leaver's own mailbox, without sending from it, and
        /// views their My files.
        #[arg(long, requires = "successor")]
        hand_over: bool,
    },
    /// The instance's backups (decision 0190): shows when they are taken, where they go, for
    /// how long they are kept, the newest ones, and whatever needs someone. `set` changes
    /// them, and `now` takes one.
    Backups {
        #[command(subcommand)]
        task: Option<BackupsTask>,
    },
    /// Background jobs that failed too often and stopped.
    Jobs,
    /// Runs a stopped job again.
    #[command(subcommand)]
    Job(JobTask),
    /// The org's policies (spec 10.2): shows one, or turns it on or off.
    #[command(subcommand)]
    Policy(PolicyTask),
}

#[derive(Subcommand, Debug)]
enum BackupsTask {
    /// Changes the backups' settings. What is left out stays as it is.
    Set(BackupsSet),
    /// Asks the backup service for a backup now.
    Now {
        /// Wait until it has ended, say how, and fail if it failed.
        #[arg(long)]
        wait: bool,
    },
}

#[derive(Args, Debug)]
struct BackupsSet {
    /// A backup every this many hours: 1, 2, 3, 4, 6, 8, 12 or 24.
    #[arg(long, value_name = "HOURS", conflicts_with = "off")]
    every: Option<u8>,
    /// No schedule: backups are taken only when asked for.
    #[arg(long)]
    off: bool,
    /// The hour of the day the schedule counts from, 0 to 23, in the time zone.
    #[arg(long, value_name = "HOUR")]
    at: Option<u8>,
    /// The schedule's time zone, such as America/Toronto.
    #[arg(long, value_name = "ZONE")]
    time_zone: Option<String>,
    /// Remove backups older than this many days. The newest good one is always kept.
    #[arg(long, value_name = "DAYS")]
    keep: Option<u16>,
    /// Write them to the install's own backups folder, on the server's machine.
    #[arg(long, conflicts_with_all = ["bucket", "region", "endpoint", "access_key_id", "secret_file"])]
    folder: bool,
    /// Write them to this S3 bucket, which must exist.
    #[arg(long)]
    bucket: Option<String>,
    /// The bucket's region; us-east-1 if none was ever given.
    #[arg(long)]
    region: Option<String>,
    /// The S3 service's address, for other services than AWS.
    #[arg(long, value_name = "URL")]
    endpoint: Option<String>,
    /// The access key's id.
    #[arg(long, value_name = "ID")]
    access_key_id: Option<String>,
    /// The file holding the secret access key. The server keeps the key sealed and never
    /// sends it back; it is asked for again when the service's address or the key's id changes.
    #[arg(long, value_name = "FILE")]
    secret_file: Option<std::path::PathBuf>,
}

#[derive(Subcommand, Debug)]
enum PolicyTask {
    /// Push to phones through the push relay, which carries no content (spec 5.10). Off, no
    /// phone is pushed to; notifications still arrive in the apps.
    MobilePush {
        /// `on` or `off`; shows it when left out.
        #[arg(value_parser = ["on", "off"])]
        set: Option<String>,
    },
    /// Every policy, with who last changed it.
    List,
    /// A new device waits for an Owner or Admin to approve it. Off, an invitation is enough.
    DeviceApproval {
        /// `on` or `off`; shows it when left out.
        #[arg(value_parser = ["on", "off"])]
        set: Option<String>,
    },
    /// A device may keep its key in software, as this command does. Off, such a device is
    /// refused when it enrols; those already enrolled stay.
    SoftwareKeys {
        /// `on` or `off`; shows it when left out.
        #[arg(value_parser = ["on", "off"])]
        set: Option<String>,
    },
    /// The most devices one person may have enrolled.
    MaxDevices {
        /// A number from 1 to 100, or `none` for no limit; shows it when left out.
        set: Option<String>,
    },
    /// Who may create spaces.
    SpaceCreation {
        /// `members` or `admins`; shows it when left out.
        #[arg(value_parser = ["members", "admins"])]
        set: Option<String>,
    },
    /// Who may send mail outside the org, of those a mailbox lets send at all.
    ExternalMail {
        /// `members`, `admins` or `nobody`; shows it when left out.
        #[arg(value_parser = ["members", "admins", "nobody"])]
        set: Option<String>,
    },
    /// Previews of links from outside the org. Turning them off forgets those kept.
    LinkPreviews {
        /// `on` or `off`; shows it when left out.
        #[arg(value_parser = ["on", "off"])]
        set: Option<String>,
    },
    /// Senders see when their mail inside the org was read.
    MailReceipts {
        /// `on` or `off`; shows it when left out.
        #[arg(value_parser = ["on", "off"])]
        set: Option<String>,
    },
    /// Emergency access waits for a second Owner or Admin.
    EmergencyApproval {
        /// `on` or `off`; shows it when left out.
        #[arg(value_parser = ["on", "off"])]
        set: Option<String>,
    },
    /// How many days something stays in the trash before it is deleted for good.
    TrashPeriod {
        /// `7`, `30` or `90`; shows it when left out.
        #[arg(value_parser = ["7", "30", "90"])]
        set: Option<String>,
    },
    /// After how many days without connecting a device deletes what it holds of the org.
    WipeAfter {
        /// `30`, `60` or `90`, or `never`; shows it when left out.
        #[arg(value_parser = ["30", "60", "90", "never"])]
        set: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum RoleTask {
    /// Gives a person an org role.
    Add { person: String, role: String },
    /// Takes an org role away. The org keeps at least one active Owner.
    Remove { person: String, role: String },
}

#[derive(Subcommand, Debug)]
enum GroupTask {
    /// Creates a group.
    Create { name: String },
    /// A group's direct members.
    Members { group: String },
    /// Adds a person or a group to a group. Groups nest at most 8 levels.
    Add { group: String, member: String },
    /// Takes a person or a group out of a group.
    Remove { group: String, member: String },
}

/// Which rows of the audit log, for `audit list` and `audit export`.
#[derive(Args, Debug)]
struct AuditFilter {
    /// Only what this person did, by id or name.
    #[arg(long)]
    by: Option<String>,
    /// Only this action, as the log names it: `grant`, `device_revoked`, `policy_changed`.
    #[arg(long)]
    action: Option<String>,
    /// Only what was done to this object, by id.
    #[arg(long)]
    object: Option<String>,
    /// Only rows from this day or time on: `2026-12-01`, or a time as RFC 3339.
    #[arg(long)]
    since: Option<String>,
    /// Only rows before this day or time.
    #[arg(long)]
    until: Option<String>,
    /// Only rows whose action or details hold this text.
    #[arg(long)]
    text: Option<String>,
}

#[derive(Subcommand, Debug)]
enum EmergencyTask {
    /// The org's requests, newest first, with what became of each.
    List,
    /// Asks for access to an object: to read it and what is in it, and change nothing.
    Request {
        /// The object's id, or a space's name.
        object: String,
        /// Why. Whoever manages it, and the org's other Owners and Admins, are told.
        #[arg(long)]
        reason: String,
        /// For how many hours, a week at most.
        #[arg(long, default_value_t = 24)]
        hours: u32,
    },
    /// Approves someone else's request that waits.
    Approve {
        /// The request's id.
        request: String,
    },
    /// Refuses someone else's request that waits.
    Refuse {
        /// The request's id.
        request: String,
    },
    /// Takes back a request that waits, or closes open access now.
    End {
        /// The request's id.
        request: String,
    },
}

#[derive(Subcommand, Debug)]
enum AuditTask {
    /// The newest rows first.
    List {
        #[command(flatten)]
        filter: AuditFilter,
        /// How many rows, at most 1000.
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// Writes every row the filter chooses to a file, one JSON object a line, oldest first.
    /// The export is itself audited.
    Export {
        /// The file to write.
        file: std::path::PathBuf,
        #[command(flatten)]
        filter: AuditFilter,
    },
    /// Has the server walk the chain, and prints its length and its newest hash. Keep the
    /// hash somewhere else: a different one for the same length, later, means the log was
    /// rewritten.
    Check,
}

#[derive(Subcommand, Debug)]
enum SpaceTask {
    /// Creates a space in the org root.
    Create {
        /// Its name.
        name: String,
        /// What it is for.
        #[arg(long)]
        description: Option<String>,
        /// Only the people and groups given access see it.
        #[arg(long)]
        restricted: bool,
        /// A person or group to make a Manager of it; may be given more than once.
        #[arg(long = "manager")]
        managers: Vec<String>,
    },
    /// Makes a person or group a Manager of a space. An Owner or Admin may for a space they
    /// cannot open, and then never themselves or a group they are in.
    Appoint {
        /// The space, by its id or its name.
        space: String,
        /// The person or group.
        manager: String,
    },
    /// Takes the Manager role on a space from a person or group.
    Dismiss {
        /// The space, by its id or its name.
        space: String,
        /// The person or group.
        manager: String,
    },
    /// Archives a space: it and everything in it can still be read, and nobody changes it
    /// until it is brought back.
    Archive {
        /// The space, by its id or its name.
        space: String,
    },
    /// Brings an archived space back.
    Restore {
        /// The space, by its id or its name.
        space: String,
    },
}

#[derive(Subcommand, Debug)]
enum MailboxTask {
    /// Makes a role mailbox, such as support@, whose mail a group's members read.
    Create {
        /// Its address: lower-case letters, digits, `.`, `_` and `-`.
        address: String,
        /// Its display name.
        #[arg(long)]
        name: String,
        /// The group whose members read it.
        #[arg(long)]
        group: String,
    },
    /// Changes a role mailbox's address, name or group. Another group's members then read all
    /// of its mail, and the old group's no longer do.
    Update {
        /// The mailbox, by its address.
        mailbox: String,
        /// A new address.
        #[arg(long)]
        address: Option<String>,
        /// A new display name.
        #[arg(long)]
        name: Option<String>,
        /// Another group to read it.
        #[arg(long)]
        group: Option<String>,
        /// Support on or off: each customer's conversation in it is then a ticket.
        #[arg(long, value_parser = ["on", "off"])]
        support: Option<String>,
        /// The key its tickets are numbered after, such as SUPPORT for SUPPORT-1.
        #[arg(long)]
        ticket_key: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum DomainTask {
    /// Adds a mail domain, such as example.com, and prints the MX, SPF, DKIM and DMARC records
    /// to publish in its DNS.
    Add {
        /// The domain.
        name: String,
    },
    /// The org's mail domains, and whether each is verified.
    List,
    /// Prints the records a domain needs, and what its last check found.
    Records {
        /// The domain.
        name: String,
    },
    /// Asks DNS for a domain's records, and says whether each is right. The domain is verified
    /// when every record works.
    Check {
        /// The domain.
        name: String,
    },
    /// Removes a domain and its DKIM key. Refused while any address is on it.
    Remove {
        /// The domain.
        name: String,
    },
}

#[derive(Subcommand, Debug)]
enum AddressTask {
    /// Gives a person or a role mailbox an external address on one of the org's domains.
    Add {
        /// The address, as local@domain.
        address: String,
        /// The person it reaches, by id or name: their own mailbox.
        #[arg(long, conflicts_with = "mailbox", required_unless_present = "mailbox")]
        user: Option<String>,
        /// The role mailbox it reaches, by its address, such as support@.
        #[arg(long)]
        mailbox: Option<String>,
    },
    /// The org's external addresses, and who each reaches.
    List,
    /// Chooses the address its mailbox's mail goes out from, where it has more than one.
    SendFrom {
        /// The address, on a verified domain.
        address: String,
    },
    /// Takes an external address away. Mail to it is then refused; its mailbox stays.
    Remove {
        /// The address.
        address: String,
    },
}

#[derive(Subcommand, Debug)]
enum JobTask {
    /// Runs a stopped job again from its first attempt.
    Retry { job: String },
}

/// Someone or something named on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Person,
    Group,
    PersonOrGroup,
}

impl Kind {
    const fn word(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Group => "group",
            Self::PersonOrGroup => "person or group",
        }
    }
}

/// The id of the person or group `given` names: its id, or a name only one of them has,
/// ignoring case.
fn principal(directory: &DirectoryView, given: &str, kind: Kind) -> anyhow::Result<String> {
    let mut candidates: Vec<(&str, &str)> = Vec::new();
    if kind != Kind::Group {
        candidates.extend(
            directory
                .people
                .iter()
                .map(|p| (p.id.as_str(), p.name.as_str())),
        );
    }
    if kind != Kind::Person {
        candidates.extend(
            directory
                .groups
                .iter()
                .map(|g| (g.id.as_str(), g.name.as_str())),
        );
    }
    named(&candidates, given, kind.word())
}

fn named(candidates: &[(&str, &str)], given: &str, what: &str) -> anyhow::Result<String> {
    let given = given.trim();
    if let Some((id, _)) = candidates
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(given))
    {
        return Ok((*id).to_owned());
    }
    let matches: Vec<&(&str, &str)> = candidates
        .iter()
        .filter(|(_, name)| name.to_lowercase() == given.to_lowercase())
        .collect();
    match matches.as_slice() {
        [(id, _)] => Ok((*id).to_owned()),
        [] => bail!("no {what} is called {given:?}"),
        _ => bail!(
            "more than one {what} is called {given:?}; use an id: {}",
            matches
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn name_of(directory: &DirectoryView, id: &str) -> String {
    directory
        .people
        .iter()
        .map(|p| (p.id.as_str(), p.name.as_str()))
        .chain(
            directory
                .groups
                .iter()
                .map(|g| (g.id.as_str(), g.name.as_str())),
        )
        .find(|(i, _)| *i == id)
        .map_or_else(|| "(unknown)".to_owned(), |(_, n)| n.to_owned())
}

fn print_json(value: &impl Serialize) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn when(at: time::OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| at.to_string())
}

/// Prints rows as columns, the first row a header.
fn table(rows: &[Vec<String>]) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for row in rows {
        let mut line = String::new();
        for (c, cell) in row.iter().enumerate() {
            if c + 1 == row.len() {
                line.push_str(cell);
            } else {
                let pad = widths.get(c).copied().unwrap_or(0);
                let _ = write!(line, "{cell:<pad$}  ");
            }
        }
        println!("{}", line.trim_end());
    }
}

#[derive(Serialize)]
struct Named {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct Done<'a> {
    done: &'a str,
}

/// What every task needs: the signed-in account, its directory, and how to print.
struct Ctx {
    account: Account,
    directory: DirectoryView,
    json: bool,
}

impl Ctx {
    /// Says what was done, as text or JSON.
    fn done(&self, what: &str) -> anyhow::Result<()> {
        if self.json {
            print_json(&Done { done: what })
        } else {
            println!("{what}");
            Ok(())
        }
    }

    fn person(&self, given: &str) -> anyhow::Result<String> {
        principal(&self.directory, given, Kind::Person)
    }

    fn name(&self, id: &str) -> String {
        name_of(&self.directory, id)
    }
}

/// Runs an admin task on the device's chosen account.
pub(crate) async fn run(device: &Device, admin: &AdminArgs) -> anyhow::Result<()> {
    let account = device.account().await?;
    device::live(&account).await?;
    let directory = device::directory(&account).await?;
    let cx = Ctx {
        account,
        directory,
        json: admin.json,
    };
    match &admin.task {
        Task::People => people(&cx.account, cx.json).await,
        Task::Invite { name } => invite(&cx, name).await,
        Task::Code { person } => code(&cx, person).await,
        Task::Withdraw { person } => withdraw(&cx, person).await,
        Task::Disable { person } => set_active(&cx, person, false).await,
        Task::Enable { person } => set_active(&cx, person, true).await,
        Task::Role(RoleTask::Add { person, role }) => set_role(&cx, person, role, true).await,
        Task::Role(RoleTask::Remove { person, role }) => set_role(&cx, person, role, false).await,
        Task::Devices { person } => {
            devices(&cx.account, &cx.directory, person.as_deref(), cx.json).await
        }
        Task::Approve { device: id } => {
            cx.account.approve_device(id).await?;
            cx.done(&format!("approved device {id}; it may now sign in"))
        }
        Task::Revoke { device: id } => {
            cx.account.revoke_device(id).await?;
            cx.done(&format!("revoked device {id}"))
        }
        Task::Groups => {
            let groups: Vec<Named> = cx
                .directory
                .groups
                .iter()
                .map(|g| Named {
                    id: g.id.clone(),
                    name: g.name.clone(),
                })
                .collect();
            listed(&groups, cx.json)
        }
        Task::Group(task) => group(&cx.account, &cx.directory, task, cx.json).await,
        Task::Spaces { all: true } => console_spaces(&cx).await,
        Task::Spaces { all: false } => {
            let spaces: Vec<Named> = cx
                .directory
                .navigation
                .iter()
                .filter(|e| e.type_name == SPACE)
                .map(|e| Named {
                    id: e.id.clone(),
                    name: e.name.clone(),
                })
                .collect();
            listed(&spaces, cx.json)
        }
        Task::Space(task) => space(&cx, task).await,
        Task::Mailboxes => mailboxes(&cx),
        Task::Mailbox(task) => mailbox(&cx, task).await,
        Task::Domain(task) => domain(&cx, task).await,
        Task::Address(task) => address(&cx, task).await,
        Task::Version => version(&cx).await,
        Task::Rename { name } => {
            cx.account.rename_org(name).await?;
            cx.done(&format!("the org is now called {}", name.trim()))
        }
        Task::Upgrade { to } => ask_to_upgrade(&cx, to).await,
        Task::Health => health(&cx).await,
        Task::Audit(task) => audit(&cx, task).await,
        Task::Emergency(task) => emergency(&cx, task).await,
        Task::Offboard {
            person,
            successor,
            hand_over,
        } => offboard(&cx, person, successor.as_deref(), *hand_over).await,
        Task::Backups { task: None } => backups(&cx).await,
        Task::Backups {
            task: Some(BackupsTask::Set(set)),
        } => {
            set_backups(&cx, set).await?;
            backups(&cx).await
        }
        Task::Backups {
            task: Some(BackupsTask::Now { wait }),
        } => back_up_now(&cx, *wait).await,
        Task::Jobs => jobs(&cx).await,
        Task::Job(JobTask::Retry { job }) => {
            cx.account.retry_job(job).await?;
            cx.done(&format!("job {job} runs again"))
        }
        Task::Policy(PolicyTask::MobilePush { set }) => {
            if let Some(set) = set {
                cx.account.set_mobile_push(set == "on").await?;
            }
            let on = cx.account.mobile_push().await?;
            cx.done(&format!("mobile push is {}", if on { "on" } else { "off" }))
        }
        Task::Policy(task) => policy(&cx, task).await,
    }
}

/// Prints ids and names, as a table or JSON.
fn listed(items: &[Named], json: bool) -> anyhow::Result<()> {
    if json {
        return print_json(&items);
    }
    let mut rows = vec![vec!["ID".to_owned(), "NAME".to_owned()]];
    rows.extend(items.iter().map(|i| vec![i.id.clone(), i.name.clone()]));
    table(&rows);
    Ok(())
}

/// A code as `--json` prints it, with its link (decision 0136).
#[derive(serde::Serialize)]
struct WithLink<'a, T> {
    #[serde(flatten)]
    issued: &'a T,
    link: String,
}

async fn invite(cx: &Ctx, name: &str) -> anyhow::Result<()> {
    let invited = cx.account.invite(name).await?;
    let link = cx.account.enrolment_link(&invited.code).await?.to_string();
    if cx.json {
        return print_json(&WithLink {
            issued: &invited,
            link,
        });
    }
    println!("invited {name}: {}", invited.user);
    println!("enrolment code: {}", invited.code);
    println!("link: {link}");
    println!("code expires: {}", when(invited.expires_at));
    println!(
        "Give the link, or the code with the org key's fingerprint for them to check, to {name} \
         outside Scribant. Opening the link on their device opens Scribant with it filled in."
    );
    Ok(())
}

async fn code(cx: &Ctx, person: &str) -> anyhow::Result<()> {
    let user = cx.person(person)?;
    let code = cx.account.issue_code(&user).await?;
    let link = cx.account.enrolment_link(&code.code).await?.to_string();
    if cx.json {
        return print_json(&WithLink {
            issued: &code,
            link,
        });
    }
    println!("enrolment code for {}: {}", cx.name(&user), code.code);
    println!("link: {link}");
    println!("code expires: {}", when(code.expires_at));
    Ok(())
}

async fn set_active(cx: &Ctx, person: &str, active: bool) -> anyhow::Result<()> {
    let user = cx.person(person)?;
    cx.account.set_person_active(&user, active).await?;
    let name = cx.name(&user);
    cx.done(&if active {
        format!("enabled {name}; each of their devices enrols again, with a code")
    } else {
        format!("disabled {name}, and revoked every device of theirs")
    })
}

async fn set_role(cx: &Ctx, person: &str, role: &str, held: bool) -> anyhow::Result<()> {
    let user = cx.person(person)?;
    cx.account.set_org_role(&user, role, held).await?;
    let name = cx.name(&user);
    cx.done(&if held {
        format!("{name} is now {role}")
    } else {
        format!("{name} is no longer {role}")
    })
}

async fn create_space(
    cx: &Ctx,
    name: &str,
    description: Option<&str>,
    restricted: bool,
    managers: &[String],
) -> anyhow::Result<()> {
    // Every Manager is found before anything is made.
    let managers = managers
        .iter()
        .map(|m| principal(&cx.directory, m, Kind::PersonOrGroup))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let space = cx
        .account
        .create_space(name, description, restricted)
        .await?;
    for manager in &managers {
        cx.account.grant(&space, manager, MANAGER).await?;
    }
    device::settled(&cx.account).await?;
    if cx.json {
        return print_json(&Named {
            id: space,
            name: name.to_owned(),
        });
    }
    println!("created space {name}: {space}");
    for manager in &managers {
        println!("{} is a Manager of it", cx.name(manager));
    }
    Ok(())
}

/// Offboards someone who leaves (spec 10.3), and says what changed hands.
async fn offboard(
    cx: &Ctx,
    person: &str,
    successor: Option<&str>,
    hand_over: bool,
) -> anyhow::Result<()> {
    let person = cx.person(person)?;
    let successor = successor.map(|s| cx.person(s)).transpose()?;
    let done = cx
        .account
        .offboard(&person, successor.as_deref(), hand_over)
        .await?;
    device::settled(&cx.account).await?;
    if cx.json {
        return print_json(&done);
    }
    println!(
        "{} is disabled, and their devices signed out",
        cx.name(&person)
    );
    if let Some(successor) = &successor {
        println!(
            "{} now owns {} of their things, and took up {} of their claims in role mailboxes; {} went back to their group",
            cx.name(successor),
            done.reowned,
            done.claims_handed,
            done.claims_released
        );
        if hand_over {
            println!(
                "{} reads their mailbox and views their My files",
                cx.name(successor)
            );
        }
    }
    Ok(())
}

/// Asks for, decides and ends emergency access (spec 4.11).
async fn emergency(cx: &Ctx, task: &EmergencyTask) -> anyhow::Result<()> {
    let one = match task {
        EmergencyTask::List => {
            let requests = cx.account.emergency_requests().await?;
            if cx.json {
                return print_json(&requests);
            }
            let mut rows = vec![vec![
                "ID".to_owned(),
                "WHO".to_owned(),
                "WHAT".to_owned(),
                "STATE".to_owned(),
                "ASKED".to_owned(),
                "UNTIL".to_owned(),
                "REASON".to_owned(),
            ]];
            rows.extend(requests.into_iter().map(|r| {
                vec![
                    r.id,
                    cx.name(&r.requester),
                    r.space_name.unwrap_or(r.object),
                    r.state,
                    when(r.requested_at),
                    r.expires_at.map(when).unwrap_or_default(),
                    r.reason,
                ]
            }));
            table(&rows);
            return Ok(());
        }
        EmergencyTask::Request {
            object,
            reason,
            hours,
        } => {
            // A space is named; anything else is known only by its id.
            let spaces = cx.account.console_spaces().await?;
            let candidates: Vec<(&str, &str)> = spaces
                .iter()
                .map(|s| (s.id.as_str(), s.name.as_str()))
                .collect();
            let object = named(&candidates, object, "space").unwrap_or_else(|_| object.clone());
            cx.account
                .request_emergency(&object, reason, Some(*hours))
                .await?
        }
        EmergencyTask::Approve { request } => cx.account.decide_emergency(request, true).await?,
        EmergencyTask::Refuse { request } => cx.account.decide_emergency(request, false).await?,
        EmergencyTask::End { request } => cx.account.end_emergency(request).await?,
    };
    device::settled(&cx.account).await?;
    if cx.json {
        return print_json(&one);
    }
    let what = one.space_name.clone().unwrap_or_else(|| one.object.clone());
    match (one.state.as_str(), one.expires_at) {
        ("granted", Some(until)) => println!(
            "{} can read {what} until {}: {}",
            cx.name(&one.requester),
            when(until),
            one.id
        ),
        ("waiting", _) => println!(
            "request {} waits for another Owner or Admin to approve it",
            one.id
        ),
        (state, _) => println!("request {}: {state}", one.id),
    }
    Ok(())
}

/// A day, taken at its first moment in UTC, or a time as RFC 3339.
fn moment(given: &str) -> anyhow::Result<time::OffsetDateTime> {
    use time::format_description::well_known::Rfc3339;
    let given = given.trim();
    if let Ok(at) = time::OffsetDateTime::parse(given, &Rfc3339) {
        return Ok(at);
    }
    let day = time::macros::format_description!("[year]-[month]-[day]");
    time::Date::parse(given, day)
        .map(|d| d.midnight().assume_utc())
        .map_err(|_| anyhow::anyhow!("{given:?} is not a day (2026-12-01) or an RFC 3339 time"))
}

fn audit_query(cx: &Ctx, filter: &AuditFilter) -> anyhow::Result<AuditQuery> {
    Ok(AuditQuery {
        actor: filter.by.as_deref().map(|p| cx.person(p)).transpose()?,
        action: filter.action.clone(),
        object: filter.object.clone(),
        from: filter.since.as_deref().map(moment).transpose()?,
        to: filter.until.as_deref().map(moment).transpose()?,
        text: filter.text.clone(),
        ..AuditQuery::default()
    })
}

/// Reads, exports and checks the org's audit log (spec 6.12, 10.1).
async fn audit(cx: &Ctx, task: &AuditTask) -> anyhow::Result<()> {
    match task {
        AuditTask::List { filter, limit } => {
            let query = AuditQuery {
                limit: *limit,
                ..audit_query(cx, filter)?
            };
            let entries = cx.account.audit_log(query).await?;
            if cx.json {
                return print_json(&entries);
            }
            let mut rows = vec![vec![
                "SEQ".to_owned(),
                "WHEN".to_owned(),
                "WHO".to_owned(),
                "ACTION".to_owned(),
                "OBJECT".to_owned(),
                "DETAILS".to_owned(),
            ]];
            rows.extend(entries.into_iter().map(|e| {
                vec![
                    e.seq.to_string(),
                    when(e.at),
                    e.actor
                        .map_or_else(|| "(server)".to_owned(), |a| cx.name(&a)),
                    e.action,
                    e.object.unwrap_or_default(),
                    e.details.to_string(),
                ]
            }));
            table(&rows);
        }
        AuditTask::Export { file, filter } => {
            // Newest first is how it is read; the file runs oldest first, as a log does.
            let mut pages = Vec::new();
            let mut before = None;
            loop {
                let query = AuditQuery {
                    before,
                    limit: 1000,
                    export: true,
                    ..audit_query(cx, filter)?
                };
                let page = cx.account.audit_log(query).await?;
                let Some(last) = page.last() else { break };
                before = Some(last.seq);
                let full = page.len() == 1000;
                pages.push(page);
                if !full {
                    break;
                }
            }
            let mut out = String::new();
            let mut count = 0usize;
            for entry in pages.iter().rev().flat_map(|p| p.iter().rev()) {
                out.push_str(&serde_json::to_string(entry)?);
                out.push('\n');
                count += 1;
            }
            std::fs::write(file, out)?;
            if cx.json {
                return print_json(&json!({ "rows": count, "file": file }));
            }
            println!("wrote {count} rows to {}", file.display());
        }
        AuditTask::Check => {
            let chain = cx.account.audit_chain().await?;
            if cx.json {
                return print_json(&chain);
            }
            println!("rows: {}", chain.rows);
            if let Some(head) = &chain.head {
                println!("newest hash: {head}");
            }
            match chain.broken_at {
                None => println!("every row holds"),
                Some(row) => bail!("row {row} does not match its contents or the row before it"),
            }
        }
    }
    Ok(())
}

/// Makes a space, or changes one there is: its Managers, and archiving (spec 10.1). A space
/// there is, is found among every space of the org, so that an Owner or Admin names one they
/// cannot open.
async fn space(cx: &Ctx, task: &SpaceTask) -> anyhow::Result<()> {
    let (given, manager) = match task {
        SpaceTask::Create {
            name,
            description,
            restricted,
            managers,
        } => {
            return create_space(cx, name, description.as_deref(), *restricted, managers).await;
        }
        SpaceTask::Appoint { space, manager } | SpaceTask::Dismiss { space, manager } => {
            (space, Some(manager))
        }
        SpaceTask::Archive { space } | SpaceTask::Restore { space } => (space, None),
    };
    let spaces = cx.account.console_spaces().await?;
    let candidates: Vec<(&str, &str)> = spaces
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str()))
        .collect();
    let id = named(&candidates, given, "space")?;
    let name = spaces
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let manager = manager
        .map(|m| principal(&cx.directory, m, Kind::PersonOrGroup))
        .transpose()?;
    let done = match (task, &manager) {
        (SpaceTask::Appoint { .. }, Some(manager)) => {
            cx.account.appoint_manager(&id, manager).await?;
            format!("{} is a Manager of {name}", cx.name(manager))
        }
        (SpaceTask::Dismiss { .. }, Some(manager)) => {
            cx.account.dismiss_manager(&id, manager).await?;
            format!("{} is no longer a Manager of {name}", cx.name(manager))
        }
        (SpaceTask::Archive { .. }, _) => {
            cx.account.archive_space(&id, true).await?;
            format!("archived {name}: it can be read, and nothing in it changes")
        }
        _ => {
            cx.account.archive_space(&id, false).await?;
            format!("{name} is back")
        }
    };
    device::settled(&cx.account).await?;
    if cx.json {
        return print_json(&Named { id, name });
    }
    println!("{done}");
    Ok(())
}

/// An address as given, without its `@`.
fn bare(address: &str) -> String {
    address
        .trim()
        .trim_start_matches('@')
        .trim_end_matches('@')
        .to_lowercase()
}

/// The role mailbox at `given`, an address with or without its `@`, or its id.
fn role_mailbox<'a>(directory: &'a DirectoryView, given: &str) -> anyhow::Result<&'a MailboxView> {
    let address = bare(given);
    directory
        .mailboxes
        .iter()
        .filter(|m| m.user.is_none())
        .find(|m| m.id == given || m.address.as_deref() == Some(address.as_str()))
        .with_context(|| format!("no role mailbox at {address}@"))
}

#[derive(Serialize)]
struct MailboxRow {
    id: String,
    address: String,
    name: String,
    group: Option<String>,
}

/// Lists the role mailboxes.
fn mailboxes(cx: &Ctx) -> anyhow::Result<()> {
    let rows: Vec<MailboxRow> = cx
        .directory
        .mailboxes
        .iter()
        .filter(|m| m.user.is_none())
        .map(|m| MailboxRow {
            id: m.id.clone(),
            address: format!("{}@", m.address.as_deref().unwrap_or_default()),
            name: m.name.clone().unwrap_or_default(),
            group: m.group.as_deref().map(|g| cx.name(g)),
        })
        .collect();
    if cx.json {
        return print_json(&rows);
    }
    let mut table_rows = vec![vec![
        "ADDRESS".to_owned(),
        "NAME".to_owned(),
        "GROUP".to_owned(),
        "ID".to_owned(),
    ]];
    table_rows.extend(
        rows.into_iter()
            .map(|r| vec![r.address, r.name, r.group.unwrap_or_default(), r.id]),
    );
    table(&table_rows);
    Ok(())
}

/// Makes or changes a role mailbox, through the Mail app.
async fn mailbox(cx: &Ctx, task: &MailboxTask) -> anyhow::Result<()> {
    let what = match task {
        MailboxTask::Create {
            address,
            name,
            group,
        } => {
            let group = principal(&cx.directory, group, Kind::Group)?;
            cx.account
                .act(
                    MAIL,
                    "mailbox.create",
                    None,
                    json!({ "address": bare(address), "name": name, "group": group }),
                )
                .await?;
            device::settled(&cx.account).await?;
            format!("created {}@, read by {}", bare(address), cx.name(&group))
        }
        MailboxTask::Update {
            mailbox,
            address,
            name,
            group,
            support,
            ticket_key,
        } => {
            let found = role_mailbox(&cx.directory, mailbox)?;
            let group = group
                .as_deref()
                .map(|g| principal(&cx.directory, g, Kind::Group))
                .transpose()?;
            if address.is_none()
                && name.is_none()
                && group.is_none()
                && support.is_none()
                && ticket_key.is_none()
            {
                bail!(
                    "nothing to change: give --address, --name, --group, --support or --ticket-key"
                );
            }
            let mut input = json!({ "mailbox": found.id });
            if let Some(address) = address {
                input["address"] = json!(bare(address));
            }
            if let Some(name) = name {
                input["name"] = json!(name);
            }
            if let Some(group) = &group {
                input["group"] = json!(group);
            }
            if let Some(support) = support {
                input["support"] = json!(support == "on");
            }
            if let Some(key) = ticket_key {
                input["ticket_key"] = json!(key);
            }
            cx.account
                .act(MAIL, "mailbox.update", Some(&found.id), input)
                .await?;
            device::settled(&cx.account).await?;
            let at = address
                .as_deref()
                .map_or_else(|| found.address.clone().unwrap_or_default(), bare);
            match &group {
                Some(group) => format!("changed {at}@, now read by {}", cx.name(group)),
                None => format!("changed {at}@"),
            }
        }
    };
    cx.done(&what)
}

/// How long a TXT record's strings may be in DNS.
const TXT_STRING: usize = 255;

/// A record as a zone file line: a TXT value is quoted, in strings of at most 255 characters.
fn zone_line(name: &str, record_type: &str, value: &str) -> String {
    let data = if record_type == "TXT" {
        value
            .as_bytes()
            .chunks(TXT_STRING)
            .map(|c| format!("\"{}\"", String::from_utf8_lossy(c)))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        value.to_owned()
    };
    format!("{name}. 3600 IN {record_type} {data}")
}

/// Prints the records a domain needs, as a table and as zone file lines.
fn print_records(domain: &MailDomainEntry) {
    let mut rows = vec![vec![
        "TYPE".to_owned(),
        "NAME".to_owned(),
        "VALUE".to_owned(),
    ]];
    rows.extend(
        domain
            .records
            .iter()
            .map(|r| vec![r.record_type.clone(), r.name.clone(), r.value.clone()]),
    );
    table(&rows);
    println!();
    println!(
        "A TXT value over {TXT_STRING} characters is published as several strings; most DNS \
         hosts split it themselves. As zone file lines:"
    );
    for r in &domain.records {
        println!("{}", zone_line(&r.name, &r.record_type, &r.value));
    }
}

fn domain_state(d: &MailDomainEntry) -> &'static str {
    match (d.checked_at, d.verified_at) {
        (None, _) => "unchecked",
        (Some(_), Some(_)) => "verified",
        (Some(_), None) => "not verified",
    }
}

/// Prints what a domain's last check found of each record.
fn print_check(domain: &MailDomainEntry) {
    println!("{}: {}", domain.name, domain_state(domain));
    for r in &domain.records {
        let mut line = format!("{:<6}{:<10}{}", r.kind.to_uppercase(), r.status, r.name);
        if let Some(note) = &r.note {
            let _ = write!(line, ": {note}");
        }
        println!("{line}");
        if r.status != "ok" {
            for found in &r.found {
                println!("      found:    {found}");
            }
            if r.status != "warning" {
                println!("      publish:  {}", r.value);
            }
        }
    }
}

async fn find_domain(cx: &Ctx, name: &str) -> anyhow::Result<MailDomainEntry> {
    let wanted = name.trim().trim_end_matches('.').to_lowercase();
    cx.account
        .mail_domains()
        .await?
        .into_iter()
        .find(|d| d.name == wanted)
        .with_context(|| format!("no mail domain {wanted} in this org"))
}

#[derive(Serialize)]
struct DomainRow {
    name: String,
    state: &'static str,
    checked_at: Option<String>,
    id: String,
}

async fn domain(cx: &Ctx, task: &DomainTask) -> anyhow::Result<()> {
    match task {
        DomainTask::Add { name } => {
            let added = cx.account.add_mail_domain(name).await?;
            if cx.json {
                return print_json(&added);
            }
            println!("added mail domain {}", added.name);
            println!(
                "Publish these records in its DNS, then run `scribant admin domain check {}`:",
                added.name
            );
            println!();
            print_records(&added);
        }
        DomainTask::List => {
            let domains = cx.account.mail_domains().await?;
            let rows: Vec<DomainRow> = domains
                .iter()
                .map(|d| DomainRow {
                    name: d.name.clone(),
                    state: domain_state(d),
                    checked_at: d.checked_at.map(when),
                    id: d.id.clone(),
                })
                .collect();
            if cx.json {
                return print_json(&rows);
            }
            if rows.is_empty() {
                println!("no mail domains");
                return Ok(());
            }
            let mut table_rows = vec![vec![
                "NAME".to_owned(),
                "STATE".to_owned(),
                "CHECKED".to_owned(),
                "ID".to_owned(),
            ]];
            table_rows.extend(rows.into_iter().map(|r| {
                vec![
                    r.name,
                    r.state.to_owned(),
                    r.checked_at.unwrap_or_else(|| "never".to_owned()),
                    r.id,
                ]
            }));
            table(&table_rows);
        }
        DomainTask::Records { name } => {
            let found = find_domain(cx, name).await?;
            if cx.json {
                return print_json(&found);
            }
            print_records(&found);
            if found.checked_at.is_some() {
                println!();
                print_check(&found);
            }
        }
        DomainTask::Check { name } => {
            let checked = cx.account.check_mail_domain(name).await?;
            if cx.json {
                return print_json(&checked);
            }
            print_check(&checked);
        }
        DomainTask::Remove { name } => {
            cx.account.remove_mail_domain(name).await?;
            return cx.done(&format!(
                "removed mail domain {}",
                name.trim().to_lowercase()
            ));
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct AddressRow {
    address: String,
    reaches: String,
    user: Option<String>,
    mailbox: String,
    sends: bool,
}

impl AddressRow {
    fn of(cx: &Ctx, a: scribant_client_core::admin::MailAddressEntry) -> Self {
        let reaches = match (&a.user, &a.role_address) {
            (Some(user), _) => cx.name(user),
            (None, Some(role)) => format!("{role}@"),
            (None, None) => "(a mailbox)".to_owned(),
        };
        Self {
            address: a.address,
            reaches,
            user: a.user,
            mailbox: a.mailbox,
            sends: a.sends,
        }
    }
}

async fn address(cx: &Ctx, task: &AddressTask) -> anyhow::Result<()> {
    match task {
        AddressTask::Add {
            address,
            user,
            mailbox,
        } => {
            let target_id = match (user, mailbox) {
                (Some(user), None) => cx.person(user)?,
                (None, Some(mailbox)) => role_mailbox(&cx.directory, mailbox)?.id.clone(),
                _ => bail!("give --user or --mailbox"),
            };
            let target = if user.is_some() {
                AddressFor::User(&target_id)
            } else {
                AddressFor::Mailbox(&target_id)
            };
            let added = AddressRow::of(cx, cx.account.add_mail_address(address, target).await?);
            if cx.json {
                return print_json(&added);
            }
            println!("{} now reaches {}", added.address, added.reaches);
        }
        AddressTask::List => {
            let rows: Vec<AddressRow> = cx
                .account
                .mail_addresses()
                .await?
                .into_iter()
                .map(|a| AddressRow::of(cx, a))
                .collect();
            if cx.json {
                return print_json(&rows);
            }
            if rows.is_empty() {
                println!("no external addresses");
                return Ok(());
            }
            let mut table_rows = vec![vec![
                "ADDRESS".to_owned(),
                "REACHES".to_owned(),
                "SENDS".to_owned(),
                "MAILBOX".to_owned(),
            ]];
            table_rows.extend(rows.into_iter().map(|r| {
                let sends = if r.sends { "yes" } else { "" };
                vec![r.address, r.reaches, sends.to_owned(), r.mailbox]
            }));
            table(&table_rows);
        }
        AddressTask::SendFrom { address } => {
            let chosen = AddressRow::of(cx, cx.account.send_mail_from(address).await?);
            if cx.json {
                return print_json(&chosen);
            }
            println!("{} now sends from {}", chosen.reaches, chosen.address);
        }
        AddressTask::Remove { address } => {
            cx.account.remove_mail_address(address).await?;
            return cx.done(&format!(
                "removed {}; its mailbox stays",
                address.trim().to_lowercase()
            ));
        }
    }
    Ok(())
}

async fn version(cx: &Ctx) -> anyhow::Result<()> {
    let server = cx.account.server_version().await?;
    if cx.json {
        return print_json(&server);
    }
    println!("The server runs Scribant {}.", server.version);
    match (&server.waiting, server.read_at) {
        (Some(release), _) => {
            println!();
            println!(
                "Scribant {} is waiting, published {}:",
                release.version, release.published
            );
            println!("  {}", release.summary);
            for change in &release.changes {
                println!("  - {change}");
            }
            if let Some(notes) = &release.notes {
                println!("  {notes}");
            }
            if let Some(apps) = &release.apps {
                println!("  It needs the Mac and iPhone apps at {apps} or later.");
            }
            println!();
            println!("To upgrade, on the server's machine, in its directory: ./upgrade");
            if server.can_upgrade {
                println!(
                    "Or, as an Owner: scribant admin upgrade --to {}",
                    release.version
                );
            }
        }
        (None, Some(at)) => println!("No newer release is waiting, as of {}.", when(at)),
        (None, None) => println!(
            "It has not read its releases feed: it has only just started, cannot reach the feed, or was told not to."
        ),
    }
    if let Some(run) = &server.upgrade {
        println!();
        println!("{}", upgraded(run));
    }
    Ok(())
}

/// Asks for the upgrade to `to`.
async fn ask_to_upgrade(cx: &Ctx, to: &str) -> anyhow::Result<()> {
    cx.account.upgrade_server(to).await?;
    cx.done(&format!(
        "asked for. `scribant admin version` says how the upgrade to {to} goes"
    ))
}

/// How the last upgrade asked for from Admin went, in a line.
fn upgraded(run: &scribant_client_core::admin::UpgradeRun) -> String {
    let (from, to) = (&run.from, &run.version);
    let at = run.finished_at.map_or_else(|| when(run.asked_at), when);
    let why = run.error.as_deref().unwrap_or("No reason was given.");
    match run.outcome.as_deref() {
        Some("done") => format!("It was upgraded from {from} to {to}, {at}."),
        Some("stopped") => {
            format!("The upgrade to {to} stopped, {at}, and nothing was changed. {why}")
        }
        Some("undone") => {
            format!("{to} did not start, so the server went back to {from}, {at}. {why}")
        }
        Some(_) => {
            format!("The upgrade to {to} failed, {at}, and {from} did not start again. {why}")
        }
        None => format!(
            "It is being upgraded from {from} to {to}: {}.",
            match run.step.as_deref() {
                Some("backup") => "taking a backup",
                Some("fetch") => "fetching the new version",
                Some("start") => "starting the new version",
                Some("back") => "going back",
                _ => "waiting to begin",
            }
        ),
    }
}

/// A size in words, as 1.4 GB.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut unit = 0;
    let mut tenths = bytes.saturating_mul(10);
    while tenths >= 10_240 && unit + 1 < UNITS.len() {
        tenths /= 1024;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit])
    }
}

fn backup_place(place: &BackupPlace) -> String {
    match place {
        BackupPlace::Folder => "the install's backups folder, on the server's machine".to_owned(),
        BackupPlace::S3 {
            bucket,
            region,
            endpoint,
            ..
        } => match endpoint {
            Some(endpoint) => format!("the S3 bucket {bucket} at {endpoint}"),
            None => format!("the S3 bucket {bucket} in {region}"),
        },
    }
}

fn backup_warning(warning: &BackupWarning) -> String {
    match warning {
        BackupWarning::ServiceNotRunning => "The backup service is not running, so no backup is being taken. On the server's machine: docker compose up -d".to_owned(),
        BackupWarning::NoSchedule => "No schedule is set: backups are taken only when asked for.".to_owned(),
        BackupWarning::NoGoodBackup => "No good backup has been made.".to_owned(),
        BackupWarning::Late { last_good } => format!("The newest good backup is from {}, which is too long ago.", when(*last_good)),
        BackupWarning::LastFailed { error } => format!("The newest backup failed: {error}"),
        BackupWarning::Place { error } => format!("The backups could not be listed or tidied: {error}"),
    }
}

async fn backups(cx: &Ctx) -> anyhow::Result<()> {
    let backups = cx.account.backups().await?;
    if cx.json {
        return print_json(&json!({ "backups": backups, "warnings": backups.warnings() }));
    }
    let settings = &backups.settings;
    if settings.every_hours == 0 {
        println!("When:   only when asked for");
    } else if settings.every_hours == 24 {
        println!(
            "When:   every day at {:02}:00, {}",
            settings.at_hour, settings.time_zone
        );
    } else {
        println!(
            "When:   every {} hours, counted from {:02}:00, {}",
            settings.every_hours, settings.at_hour, settings.time_zone
        );
    }
    println!("Where:  {}", backup_place(&settings.place));
    match backups.kept {
        Some(kept) => println!(
            "Kept:   {} days; {} there now, {}",
            settings.keep_days,
            if kept.count == 1 {
                "1 backup".to_owned()
            } else {
                format!("{} backups", kept.count)
            },
            size(kept.bytes)
        ),
        None => println!("Kept:   {} days", settings.keep_days),
    }
    match &backups.last_good {
        Some(good) => println!(
            "The last good backup was {}: {}, {}.",
            when(good.finished_at),
            good.name.as_deref().unwrap_or_default(),
            size(good.bytes)
        ),
        None => println!("No backup has been made."),
    }
    if let Some(since) = backups.running_since {
        println!("A backup is being taken, since {}.", when(since));
    } else if let Some(asked) = backups.asked_at {
        println!("A backup was asked for at {}.", when(asked));
    }
    for warning in backups.warnings() {
        println!("Warning: {}", backup_warning(&warning));
    }
    Ok(())
}

async fn set_backups(cx: &Ctx, set: &BackupsSet) -> anyhow::Result<()> {
    let mut settings = cx.account.backups().await?.settings;
    if set.off {
        settings.every_hours = 0;
    } else if let Some(every) = set.every {
        settings.every_hours = every;
    }
    if let Some(at) = set.at {
        settings.at_hour = at;
    }
    if let Some(zone) = &set.time_zone {
        settings.time_zone.clone_from(zone);
    }
    if let Some(keep) = set.keep {
        settings.keep_days = keep;
    }
    let to_bucket = set.bucket.is_some()
        || set.region.is_some()
        || set.endpoint.is_some()
        || set.access_key_id.is_some()
        || set.secret_file.is_some();
    if set.folder {
        settings.place = BackupPlace::Folder;
    } else if to_bucket {
        let (bucket, region, endpoint, access_key_id) = match settings.place {
            BackupPlace::S3 {
                bucket,
                region,
                endpoint,
                access_key_id,
            } => (Some(bucket), Some(region), endpoint, Some(access_key_id)),
            BackupPlace::Folder => (None, None, None, None),
        };
        settings.place = BackupPlace::S3 {
            bucket: set
                .bucket
                .clone()
                .or(bucket)
                .context("--bucket is needed: which bucket backups go to")?,
            region: set
                .region
                .clone()
                .or(region)
                .unwrap_or_else(|| "us-east-1".to_owned()),
            endpoint: set.endpoint.clone().or(endpoint),
            access_key_id: set
                .access_key_id
                .clone()
                .or(access_key_id)
                .context("--access-key-id is needed")?,
        };
    }
    let secret = match &set.secret_file {
        Some(file) => Some(
            std::fs::read_to_string(file)
                .with_context(|| format!("reading {}", file.display()))?
                .trim()
                .to_owned(),
        ),
        None => None,
    };
    cx.account.set_backups(settings, secret).await?;
    Ok(())
}

/// How often `backups now --wait` asks how the backup is going, and for how long at most.
const BACKUP_POLL: std::time::Duration = std::time::Duration::from_secs(2);
const BACKUP_WAIT: std::time::Duration = std::time::Duration::from_hours(12);

async fn back_up_now(cx: &Ctx, wait: bool) -> anyhow::Result<()> {
    let before = cx.account.backups().await?;
    if !before.service_running() {
        bail!("{}", backup_warning(&BackupWarning::ServiceNotRunning));
    }
    cx.account.back_up_now().await?;
    if !wait {
        return cx.done("a backup was asked for; `scribant admin backups` says how it ended");
    }
    let asked = before.now;
    let started = std::time::Instant::now();
    loop {
        tokio::time::sleep(BACKUP_POLL).await;
        let now = cx.account.backups().await?;
        if let Some(last) = now.last.as_ref().filter(|last| last.finished_at >= asked) {
            if !last.good {
                bail!(
                    "the backup failed: {}",
                    last.error.as_deref().unwrap_or("no reason was recorded")
                );
            }
            if cx.json {
                return print_json(&last);
            }
            println!(
                "The backup is good: {}, {}.",
                last.name.as_deref().unwrap_or_default(),
                size(last.bytes)
            );
            return Ok(());
        }
        if !now.service_running() {
            bail!("{}", backup_warning(&BackupWarning::ServiceNotRunning));
        }
        if started.elapsed() > BACKUP_WAIT {
            bail!("the backup has not ended after twelve hours");
        }
    }
}

async fn jobs(cx: &Ctx) -> anyhow::Result<()> {
    let jobs = cx.account.parked_jobs().await?;
    if cx.json {
        return print_json(&jobs);
    }
    if jobs.is_empty() {
        println!("no stopped jobs");
        return Ok(());
    }
    let mut rows = vec![vec![
        "ID".to_owned(),
        "KIND".to_owned(),
        "TRIES".to_owned(),
        "QUEUED".to_owned(),
        "LAST ERROR".to_owned(),
    ]];
    rows.extend(jobs.into_iter().map(|j| {
        vec![
            j.id,
            j.kind,
            j.attempts.to_string(),
            when(j.created_at),
            j.last_error.unwrap_or_default(),
        ]
    }));
    table(&rows);
    Ok(())
}

/// Withdraws a person's unused enrolment code, and says whether there was one.
async fn withdraw(cx: &Ctx, person: &str) -> anyhow::Result<()> {
    let user = cx.person(person)?;
    let name = cx.name(&user);
    cx.done(&if cx.account.withdraw_code(&user).await? {
        format!("withdrew {name}'s enrolment code; it no longer works")
    } else {
        format!("{name} has no enrolment code to withdraw")
    })
}

/// The policy a task is about, by its command's name, and what to set it to, if anything.
fn asked_policy(
    task: &PolicyTask,
) -> anyhow::Result<(
    Option<&'static str>,
    Option<scribant_client_core::admin::PolicyValue>,
)> {
    use scribant_client_core::admin::PolicyValue;
    let on = |set: &str| set == "on";
    Ok(match task {
        PolicyTask::List | PolicyTask::MobilePush { .. } => (None, None),
        PolicyTask::DeviceApproval { set } => (
            Some("device-approval"),
            set.as_deref().map(|s| PolicyValue::DeviceApproval(on(s))),
        ),
        PolicyTask::SoftwareKeys { set } => (
            Some("software-keys"),
            set.as_deref().map(|s| PolicyValue::SoftwareKeys(on(s))),
        ),
        PolicyTask::MaxDevices { set } => (
            Some("max-devices"),
            match set.as_deref() {
                None => None,
                Some("none") => Some(PolicyValue::MaxDevices(None)),
                // On the wire, none is no limit: it is said as `none` here, never as 0.
                Some(most) => Some(PolicyValue::MaxDevices(Some(
                    most.parse().ok().filter(|most| *most != 0).ok_or_else(|| {
                        anyhow::anyhow!(
                            "{most:?} is not a number of devices from 1 to 100, or `none`"
                        )
                    })?,
                ))),
            },
        ),
        PolicyTask::SpaceCreation { set } => (
            Some("space-creation"),
            set.clone().map(PolicyValue::SpaceCreation),
        ),
        PolicyTask::ExternalMail { set } => (
            Some("external-mail"),
            set.clone().map(PolicyValue::ExternalMail),
        ),
        PolicyTask::LinkPreviews { set } => (
            Some("link-previews"),
            set.as_deref().map(|s| PolicyValue::ExternalPreviews(on(s))),
        ),
        PolicyTask::MailReceipts { set } => (
            Some("mail-receipts"),
            set.as_deref().map(|s| PolicyValue::MailReceipts(on(s))),
        ),
        PolicyTask::EmergencyApproval { set } => (
            Some("emergency-approval"),
            set.as_deref()
                .map(|s| PolicyValue::EmergencyApproval(on(s))),
        ),
        // The values are the ones the command takes, so each is a number, or `never`.
        PolicyTask::TrashPeriod { set } => (
            Some("trash-period"),
            set.as_deref()
                .and_then(|days| days.parse().ok())
                .map(PolicyValue::TrashDays),
        ),
        PolicyTask::WipeAfter { set } => (
            Some("wipe-after"),
            set.as_deref()
                .map(|days| PolicyValue::WipeDays(days.parse().ok())),
        ),
    })
}

/// Sets a policy if a value is given, then says what it is set to; `list` shows them all,
/// with who last changed each. `policy mobile-push` is answered where it always was.
async fn policy(cx: &Ctx, task: &PolicyTask) -> anyhow::Result<()> {
    let (asked, change) = asked_policy(task)?;
    if let Some(change) = change {
        cx.account.set_policy(change).await?;
    }
    let policies = cx.account.policies().await?;
    let on_off = |on: bool| if on { "on" } else { "off" }.to_owned();
    // Each policy by its command's name, its value, and the name the server keeps who changed
    // it under.
    let all = [
        (
            "device-approval",
            on_off(policies.device_approval),
            "device_approval",
        ),
        (
            "software-keys",
            on_off(policies.software_keys),
            "software_keys",
        ),
        (
            "max-devices",
            policies
                .max_devices
                .map_or_else(|| "none".to_owned(), |most| most.to_string()),
            "max_devices",
        ),
        (
            "space-creation",
            policies.space_creation.clone(),
            "space_creation",
        ),
        (
            "external-mail",
            policies.external_mail.clone(),
            "external_mail",
        ),
        (
            "link-previews",
            on_off(policies.external_previews),
            "external_previews",
        ),
        (
            "mail-receipts",
            on_off(policies.mail_receipts),
            "mail_receipts",
        ),
        (
            "emergency-approval",
            on_off(policies.emergency_approval),
            "emergency_approval",
        ),
        ("mobile-push", on_off(policies.mobile_push), "mobile_push"),
        (
            "trash-period",
            format!("{} days", policies.trash_days),
            "trash_days",
        ),
        (
            "wipe-after",
            policies
                .wipe_days
                .map_or_else(|| "never".to_owned(), |days| format!("{days} days")),
            "wipe_days",
        ),
    ];
    if let Some(asked) = asked {
        let value = all
            .iter()
            .find(|(name, ..)| *name == asked)
            .map(|(_, value, _)| value.clone())
            .unwrap_or_default();
        return cx.done(&format!("{asked} is {value}"));
    }
    if cx.json {
        return print_json(&policies);
    }
    let mut rows = vec![vec![
        "POLICY".to_owned(),
        "VALUE".to_owned(),
        "CHANGED BY".to_owned(),
        "CHANGED".to_owned(),
    ]];
    for (name, value, kept) in all {
        let changed = policies.changed.iter().find(|c| c.policy == kept);
        rows.push(vec![
            name.to_owned(),
            value,
            changed.map(|c| cx.name(&c.by)).unwrap_or_default(),
            changed.map(|c| when(c.at)).unwrap_or_default(),
        ]);
    }
    table(&rows);
    Ok(())
}

/// A count of bytes as a person reads it: `512 bytes`, `1.5 MB`.
fn bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if n < 1000 {
        return format!("{n} bytes");
    }
    // Tenths of the unit, in whole numbers.
    let mut tenths = n / 100;
    let mut unit = 0;
    while tenths >= 10_000 && unit + 1 < UNITS.len() {
        tenths /= 1000;
        unit += 1;
    }
    format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit])
}

async fn console_spaces(cx: &Ctx) -> anyhow::Result<()> {
    let spaces = cx.account.console_spaces().await?;
    if cx.json {
        return print_json(&spaces);
    }
    let mut rows = vec![vec![
        "ID".to_owned(),
        "NAME".to_owned(),
        "KIND".to_owned(),
        "MANAGERS".to_owned(),
        "PEOPLE".to_owned(),
        "ITEMS".to_owned(),
        "SIZE".to_owned(),
        "LAST CHANGED".to_owned(),
    ]];
    rows.extend(spaces.into_iter().map(|s| {
        let managers: Vec<String> = s.managers.iter().map(|m| cx.name(m)).collect();
        vec![
            s.id,
            s.name,
            match (s.archived, s.open) {
                (true, _) => "archived",
                (false, true) => "open",
                (false, false) => "restricted",
            }
            .to_owned(),
            managers.join(", "),
            s.people.to_string(),
            s.items.to_string(),
            bytes(s.bytes),
            when(s.changed_at),
        ]
    }));
    table(&rows);
    Ok(())
}

async fn health(cx: &Ctx) -> anyhow::Result<()> {
    let health = cx.account.health().await?;
    if cx.json {
        return print_json(&health);
    }
    if health.jobs.is_empty() {
        println!("jobs: none waiting");
    }
    for job in &health.jobs {
        println!(
            "jobs: {} of {} waiting, the oldest due {}",
            job.waiting,
            job.kind,
            when(job.oldest_due_at)
        );
    }
    println!(
        "search: {}",
        match health.index_behind() {
            0 => "the index is up to date".to_owned(),
            1 => "the index is 1 change behind".to_owned(),
            n => format!("the index is {n} changes behind"),
        }
    );
    println!(
        "storage: {} of file content in {} pieces; the database takes {}",
        bytes(health.content_bytes),
        health.contents,
        bytes(health.database_bytes)
    );
    Ok(())
}

async fn people(account: &Account, json: bool) -> anyhow::Result<()> {
    let people = account.people().await?;
    if json {
        return print_json(&people);
    }
    let mut rows = vec![vec![
        "ID".to_owned(),
        "NAME".to_owned(),
        "STATE".to_owned(),
        "ROLES".to_owned(),
        "DEVICES".to_owned(),
        "LAST SEEN".to_owned(),
    ]];
    rows.extend(people.into_iter().map(|p| {
        // Someone added whose first device has not enrolled is still only invited.
        let state = match (p.active, p.enrolled) {
            (false, _) => "disabled",
            (true, false) => "invited",
            (true, true) => "active",
        };
        vec![
            p.id,
            p.name,
            state.to_owned(),
            p.roles.join(", "),
            p.devices.to_string(),
            p.last_seen_at.map_or_else(|| "never".to_owned(), when),
        ]
    }));
    table(&rows);
    Ok(())
}

async fn devices(
    account: &Account,
    directory: &DirectoryView,
    person: Option<&str>,
    json: bool,
) -> anyhow::Result<()> {
    // One person's, or the whole org's in one read.
    let all = match person {
        Some(person) => {
            let user = principal(directory, person, Kind::Person)?;
            account
                .devices(Some(&user))
                .await
                .with_context(|| format!("listing {}'s devices", name_of(directory, &user)))?
        }
        None => account.all_devices().await?,
    };
    if json {
        return print_json(&all);
    }
    let mut rows = vec![vec![
        "ID".to_owned(),
        "PERSON".to_owned(),
        "NAME".to_owned(),
        "PLATFORM".to_owned(),
        "KEY".to_owned(),
        "STATE".to_owned(),
        "LAST SEEN".to_owned(),
    ]];
    rows.extend(all.into_iter().map(|d| {
        vec![
            d.id,
            name_of(directory, &d.user),
            d.name,
            d.platform,
            d.key_kind,
            d.state,
            d.last_seen_at.map_or_else(|| "never".to_owned(), when),
        ]
    }));
    table(&rows);
    Ok(())
}

async fn group(
    account: &Account,
    directory: &DirectoryView,
    task: &GroupTask,
    json: bool,
) -> anyhow::Result<()> {
    match task {
        GroupTask::Create { name } => {
            let id = account.create_group(name).await?;
            if json {
                return print_json(&Named {
                    id,
                    name: name.clone(),
                });
            }
            println!("created group {name}: {id}");
        }
        GroupTask::Members { group } => {
            let group = principal(directory, group, Kind::Group)?;
            let members: Vec<Named> = account
                .group_members(&group)
                .await?
                .into_iter()
                .map(|id| Named {
                    name: name_of(directory, &id),
                    id,
                })
                .collect();
            if json {
                return print_json(&members);
            }
            let mut rows = vec![vec!["ID".to_owned(), "NAME".to_owned()]];
            rows.extend(members.into_iter().map(|m| vec![m.id, m.name]));
            table(&rows);
        }
        GroupTask::Add { group, member } | GroupTask::Remove { group, member } => {
            let adding = matches!(task, GroupTask::Add { .. });
            let group = principal(directory, group, Kind::Group)?;
            let member = principal(directory, member, Kind::PersonOrGroup)?;
            account.set_group_member(&group, &member, adding).await?;
            let (member, group) = (name_of(directory, &member), name_of(directory, &group));
            let what = if adding {
                format!("added {member} to {group}")
            } else {
                format!("took {member} out of {group}")
            };
            if json {
                return print_json(&Done { done: &what });
            }
            println!("{what}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn txt_records_are_split_into_strings_for_a_zone_file() {
        assert_eq!(
            zone_line("acme.com", "MX", "10 acme.scribant.example."),
            "acme.com. 3600 IN MX 10 acme.scribant.example."
        );
        let long = format!("v=DKIM1; k=rsa; p={}", "A".repeat(400));
        let line = zone_line("s._domainkey.acme.com", "TXT", &long);
        let strings: Vec<&str> = line.split_once("TXT ").unwrap().1.split("\" \"").collect();
        assert_eq!(strings.len(), 2);
        assert_eq!(strings[0].len(), 1 + TXT_STRING);
        assert_eq!(
            line.split_once("TXT ")
                .unwrap()
                .1
                .replace("\" \"", "")
                .trim_matches('"'),
            long
        );
    }

    #[test]
    fn names_resolve_by_id_or_unique_name() {
        let candidates = [("id-1", "Ada"), ("id-2", "Ben"), ("id-3", "ben")];
        assert_eq!(named(&candidates, "ada", "person").unwrap(), "id-1");
        assert_eq!(named(&candidates, "ID-2", "person").unwrap(), "id-2");
        assert!(
            named(&candidates, "Ben", "person")
                .unwrap_err()
                .to_string()
                .contains("more than one")
        );
        assert!(
            named(&candidates, "Cy", "person")
                .unwrap_err()
                .to_string()
                .contains("no person")
        );
    }
}
