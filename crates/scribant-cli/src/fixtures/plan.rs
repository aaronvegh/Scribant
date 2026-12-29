//! The fixture's script, from `team.toml`, laid out as a timeline of acts (decision 0071).
//!
//! The script names the team, its groups, role mailboxes and channels, and holds hand-written
//! scenes: short exchanges in Chat and conversations in Mail. Each working day draws scenes at
//! random, by weight, casts them from the team, and gives each line its own time. Steps that
//! would fall after today are left out, so the newest conversations are still waiting.
//!
//! **A chat scene's lines:**
//! - `A: text` posts in the conversation;
//! - `B> text` replies in the thread of the scene's first message;
//! - `B>> text` replies there and also in the conversation.
//!
//! In a line, `@A` mentions the person cast as A, and `{A}` is their first name.
//!
//! **A mail scene** is sent by A to its recipients, then follows its `then` steps:
//! - `B: text` is a reply to everyone on the latest item;
//! - `B approve`, `B decline`, `B claim`, `B done` and `B star`.
//!
//! Recipients are `owner`, `claude`, a group's name (one of its members, cast in turn as B,
//! C…), `group:Name` (the whole group) or `@address` (a role mailbox). `M` is a member of the
//! role mailbox the mail went to, who answers from it.
//!
//! **A bug scene** is an issue filed by A, a member of its `from`, in the team's issue list
//! (decision 0104). T is the person who triages, the list's maker; B, from its `assign`, is
//! who it goes to; C is another engineer. Its `then` steps, hours apart:
//! - `T triage` gives it the scene's severity, B as its assignee, and the next milestone due;
//! - `B progress`, `B fixed`, `B wontfix` and `B open` move it;
//! - `C: text` comments on it.
//!
//! Support from outside is in [`support`], and Docs and Files in [`library`].

mod library;
mod support;

use std::collections::BTreeMap;

use anyhow::{Context as _, bail};
use serde::Deserialize;
use time::{Duration, OffsetDateTime, Time, UtcOffset, Weekday};

use super::random::Random;
pub(super) use library::{
    Content, DocEdit, DocumentScene, FileDecl, FolderDecl, NewDocument, Place, Start,
};
pub(super) use support::{CustomerDecl, HeldDecl, OutsideDecl, SupportScene, WriteIn, domain_of};

/// The script.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Script {
    /// The open space the channels are in.
    pub(super) space: SpaceDecl,
    pub(super) owner: OwnerDecl,
    pub(super) claude: ClaudeDecl,
    pub(super) people: Vec<PersonDecl>,
    pub(super) groups: Vec<String>,
    pub(super) mailboxes: Vec<MailboxDecl>,
    pub(super) channels: Vec<ChannelDecl>,
    #[serde(default)]
    pub(super) words: BTreeMap<String, Vec<String>>,
    pub(super) scenes: Vec<Scene>,
    pub(super) mail: Vec<MailScene>,
    pub(super) issues: IssuesDecl,
    #[serde(default)]
    pub(super) bugs: Vec<BugScene>,
    /// The org's mail domain, and its support mailboxes.
    #[serde(default)]
    pub(super) outside: Option<OutsideDecl>,
    #[serde(default)]
    pub(super) customers: Vec<CustomerDecl>,
    #[serde(default)]
    pub(super) support: Vec<SupportScene>,
    #[serde(default)]
    pub(super) held: Vec<HeldDecl>,
    #[serde(default)]
    pub(super) folders: Vec<FolderDecl>,
    #[serde(default)]
    pub(super) documents: Vec<DocumentScene>,
    #[serde(default)]
    pub(super) files: Vec<FileDecl>,
    /// What the large org's other teams are named from.
    #[serde(default)]
    pub(super) large: LargeDecl,
}

/// The large org's other teams' names (decision 0167): their products, in order, and first and
/// last names for their people, drawn by the seed.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LargeDecl {
    pub(super) products: Vec<String>,
    pub(super) first: Vec<String>,
    pub(super) last: Vec<String>,
}

/// The team's issue list.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssuesDecl {
    pub(super) name: String,
    pub(super) key: String,
    pub(super) description: String,
    /// Who makes it, manages the space, and triages: a person's name.
    pub(super) by: String,
    pub(super) components: Vec<String>,
    pub(super) milestones: Vec<MilestoneDecl>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MilestoneDecl {
    pub(super) name: String,
    /// Days from today it is due; one already past is closed.
    pub(super) due_days: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BugScene {
    /// `owner`, `claude`, or a group whose member files it.
    pub(super) from: String,
    /// `owner`, `claude`, or a group whose member it is assigned to.
    #[serde(default = "engineering")]
    pub(super) assign: String,
    pub(super) title: String,
    pub(super) text: String,
    #[serde(default)]
    pub(super) component: Option<String>,
    pub(super) severity: String,
    #[serde(default)]
    pub(super) then: Vec<String>,
    #[serde(default = "one")]
    pub(super) weight: u32,
}

fn engineering() -> String {
    "Engineering".into()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SpaceDecl {
    pub(super) name: String,
    pub(super) description: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnerDecl {
    pub(super) title: String,
    pub(super) groups: Vec<String>,
    pub(super) folders: Vec<String>,
    pub(super) labels: Vec<String>,
    pub(super) templates: Vec<TemplateDecl>,
    /// Files mail from these mailboxes, by address, into the first folder.
    pub(super) file_from: Vec<String>,
    pub(super) away_subject: String,
    pub(super) away_text: String,
    pub(super) draft_subject: String,
    pub(super) draft_text: String,
    pub(super) scheduled_subject: String,
    pub(super) scheduled_text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ClaudeDecl {
    pub(super) title: String,
    pub(super) groups: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TemplateDecl {
    pub(super) name: String,
    pub(super) subject: String,
    pub(super) text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PersonDecl {
    pub(super) name: String,
    pub(super) title: String,
    pub(super) groups: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MailboxDecl {
    pub(super) address: String,
    pub(super) name: String,
    pub(super) group: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChannelDecl {
    pub(super) name: String,
    /// `open`, `private` or `announcement`.
    pub(super) kind: String,
    pub(super) topic: String,
    /// Whose members join it; `everyone` for the whole team.
    pub(super) groups: Vec<String>,
    /// Who makes it: `owner`, or a person's name.
    pub(super) by: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scene {
    /// A channel's name, `direct` for two people, or `group-direct` for three.
    #[serde(rename = "where")]
    pub(super) place: String,
    /// The groups its cast comes from; the conversation's members when empty.
    #[serde(default)]
    pub(super) cast: Vec<String>,
    #[serde(default = "one")]
    pub(super) weight: u32,
    pub(super) lines: Vec<String>,
    /// `B 0 👍`: B reacts to line 0; `* 0 🎉`: a few of the conversation's members do.
    #[serde(default)]
    pub(super) react: Vec<String>,
    /// The line that is pinned.
    #[serde(default)]
    pub(super) pin: Option<usize>,
    /// A line's author changes it a little later: `[line, "new text"]`.
    #[serde(default)]
    pub(super) edit: Option<(usize, String)>,
    /// Parts always played by the Owner or Claude: `{ B = "claude" }`.
    #[serde(default)]
    pub(super) fixed: BTreeMap<char, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MailScene {
    /// `owner`, `claude`, or a group whose member sends it.
    pub(super) from: String,
    pub(super) to: Vec<String>,
    #[serde(default)]
    pub(super) cc: Vec<String>,
    #[serde(default)]
    pub(super) bcc: Vec<String>,
    pub(super) subject: String,
    pub(super) text: String,
    #[serde(default)]
    pub(super) then: Vec<String>,
    #[serde(default)]
    pub(super) approval: bool,
    #[serde(default)]
    pub(super) respond_days: Option<i64>,
    #[serde(default)]
    pub(super) importance: Option<String>,
    #[serde(default = "one")]
    pub(super) weight: u32,
}

const fn one() -> u32 {
    1
}

impl Script {
    /// The script in `text`, checked.
    pub(super) fn parse(text: &str) -> anyhow::Result<Self> {
        let script: Self = toml::from_str(text).context("the fixture script")?;
        let groups: Vec<&str> = script.groups.iter().map(String::as_str).collect();
        let known = |g: &str| groups.contains(&g) || g == "everyone";
        for g in script
            .people
            .iter()
            .flat_map(|p| &p.groups)
            .chain(&script.owner.groups)
            .chain(&script.claude.groups)
            .chain(script.channels.iter().flat_map(|c| &c.groups))
            .chain(script.mailboxes.iter().map(|m| &m.group))
            .chain(script.scenes.iter().flat_map(|s| &s.cast))
        {
            if !known(g) {
                bail!("the fixture script names an unknown group {g:?}");
            }
        }
        for scene in &script.scenes {
            let place = scene.place.as_str();
            if place != "direct"
                && place != "group-direct"
                && !script.channels.iter().any(|c| c.name == place)
            {
                bail!("a scene is in an unknown channel {place:?}");
            }
            for line in &scene.lines {
                chat_line(line)?;
            }
        }
        for mail in &script.mail {
            for step in &mail.then {
                mail_step(step)?;
            }
        }
        let cast = |g: &str| known(g) || g == "owner" || g == "claude";
        for bug in &script.bugs {
            if !cast(&bug.from) || !cast(&bug.assign) {
                bail!("a bug scene names an unknown group in {:?}", bug.title);
            }
            if let Some(c) = &bug.component
                && !script.issues.components.contains(c)
            {
                bail!("a bug scene names an unknown component {c:?}");
            }
            if !["low", "medium", "high", "critical"].contains(&bug.severity.as_str()) {
                bail!("a bug scene's severity is low, medium, high or critical");
            }
            for step in &bug.then {
                bug_step(step)?;
            }
        }
        support::check(&script)?;
        library::check(&script)?;
        Ok(script)
    }
}

/// Who someone is in the timeline: an index into the team.
pub(super) type Who = usize;

/// The team as the timeline casts it.
#[derive(Debug, Clone)]
pub(super) struct Member {
    /// Their own name, as others see and mention them.
    pub(super) name: String,
    /// Who they are in the script: its name for their place in the team, by which the script
    /// names who makes what. In the script's own team it is their name; in the large org's
    /// other teams someone else stands in that place (decision 0167).
    pub(super) slot: String,
    pub(super) groups: Vec<String>,
}

/// An act laid out before it happens refers to an earlier one by its index.
pub(super) type ActRef = usize;

#[derive(Debug, Clone)]
pub(super) enum Conversation {
    Channel(String),
    Direct(Vec<Who>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Address {
    Person(Who),
    Group(String),
    Mailbox(String),
}

#[derive(Debug, Clone)]
pub(super) enum Act {
    Post {
        by: Who,
        conversation: Conversation,
        text: String,
        thread: Option<ActRef>,
        also_in_channel: bool,
    },
    Edit {
        by: Who,
        message: ActRef,
        text: String,
    },
    React {
        by: Who,
        message: ActRef,
        emoji: String,
    },
    Pin {
        by: Who,
        message: ActRef,
    },
    Send(Box<Send>),
    ReadMail {
        by: Who,
        item: ActRef,
    },
    Decide {
        by: Who,
        item: ActRef,
        approve: bool,
    },
    Claim {
        by: Who,
        item: ActRef,
        mailbox: String,
    },
    Done {
        by: Who,
        item: ActRef,
        mailbox: String,
    },
    Star {
        by: Who,
        item: ActRef,
    },
    FileIssue {
        by: Who,
        title: String,
        text: String,
        component: Option<String>,
    },
    Triage {
        by: Who,
        issue: ActRef,
        severity: String,
        assignee: Who,
        milestone: Option<String>,
    },
    IssueStatus {
        by: Who,
        issue: ActRef,
        status: String,
    },
    IssueComment {
        by: Who,
        issue: ActRef,
        text: String,
    },
    /// Mail from outside, through the gateway.
    WriteIn(Box<WriteIn>),
    /// A reply to the customer from a support mailbox, or an internal note.
    Answer {
        by: Who,
        item: ActRef,
        mailbox: String,
        text: String,
        note: bool,
    },
    SetTicket {
        by: Who,
        item: ActRef,
        mailbox: String,
        status: Option<String>,
        priority: Option<String>,
    },
    LinkTicket {
        by: Who,
        item: ActRef,
        mailbox: String,
        issue: ActRef,
    },
    /// Held mail let through.
    Release {
        by: Who,
        item: ActRef,
    },
    /// A folder in the team's space, shared with `group` as its editors.
    Folder {
        by: Who,
        name: String,
        group: String,
    },
    Document(Box<NewDocument>),
    DocEdit {
        by: Who,
        document: ActRef,
        edit: DocEdit,
    },
    Upload {
        by: Who,
        folder: ActRef,
        name: String,
        content: Content,
    },
    NewVersion {
        by: Who,
        file: ActRef,
        content: Content,
    },
    CheckOut {
        by: Who,
        file: ActRef,
    },
}

impl Act {
    /// The earlier acts it refers to.
    fn refs_mut(&mut self) -> Vec<&mut ActRef> {
        let mut out: Vec<&mut ActRef> = Vec::new();
        match self {
            Self::Post { thread, .. } => out.extend(thread.as_mut()),
            Self::Edit { message, .. }
            | Self::React { message, .. }
            | Self::Pin { message, .. } => {
                out.push(message);
            }
            Self::Send(send) => out.extend(send.reply_to.as_mut()),
            Self::ReadMail { item, .. }
            | Self::Decide { item, .. }
            | Self::Claim { item, .. }
            | Self::Done { item, .. }
            | Self::Star { item, .. }
            | Self::Answer { item, .. }
            | Self::SetTicket { item, .. }
            | Self::Release { item, .. } => out.push(item),
            Self::FileIssue { .. } | Self::Folder { .. } => {}
            Self::Triage { issue, .. }
            | Self::IssueStatus { issue, .. }
            | Self::IssueComment { issue, .. } => out.push(issue),
            Self::WriteIn(w) => {
                out.extend(w.conversation.as_mut());
                out.extend(w.answers.as_mut());
            }
            Self::LinkTicket { item, issue, .. } => {
                out.push(item);
                out.push(issue);
            }
            Self::Document(d) => {
                if let Place::Folder(f) = &mut d.place {
                    out.push(f);
                }
                if let Start::Template(t) = &mut d.start {
                    out.push(t);
                }
            }
            Self::DocEdit { document, edit, .. } => {
                out.push(document);
                out.extend(edit.refs());
            }
            Self::Upload { folder, .. } => out.push(folder),
            Self::NewVersion { file, .. } | Self::CheckOut { file, .. } => out.push(file),
        }
        out
    }

    /// Who does it.
    pub(super) fn by(&self) -> Who {
        match self {
            Self::Post { by, .. }
            | Self::Edit { by, .. }
            | Self::React { by, .. }
            | Self::Pin { by, .. }
            | Self::ReadMail { by, .. }
            | Self::Decide { by, .. }
            | Self::Claim { by, .. }
            | Self::Done { by, .. }
            | Self::Star { by, .. }
            | Self::FileIssue { by, .. }
            | Self::Triage { by, .. }
            | Self::IssueStatus { by, .. }
            | Self::IssueComment { by, .. }
            | Self::Answer { by, .. }
            | Self::SetTicket { by, .. }
            | Self::LinkTicket { by, .. }
            | Self::Release { by, .. }
            | Self::Folder { by, .. }
            | Self::DocEdit { by, .. }
            | Self::Upload { by, .. }
            | Self::NewVersion { by, .. }
            | Self::CheckOut { by, .. } => *by,
            Self::Send(send) => send.by,
            Self::WriteIn(w) => w.by,
            Self::Document(d) => d.by,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Send {
    pub(super) by: Who,
    /// A role mailbox to send from, by address; the sender's own when `None`.
    pub(super) from: Option<String>,
    pub(super) to: Vec<Address>,
    pub(super) cc: Vec<Address>,
    pub(super) bcc: Vec<Address>,
    pub(super) subject: String,
    pub(super) text: String,
    pub(super) reply_to: Option<ActRef>,
    pub(super) approval: bool,
    pub(super) respond_by: Option<OffsetDateTime>,
    pub(super) importance: Option<String>,
}

/// An act and when it happens.
#[derive(Debug, Clone)]
pub(super) struct Timed {
    pub(super) at: OffsetDateTime,
    pub(super) act: Act,
}

/// How much to lay out.
#[derive(Debug, Clone, Copy)]
pub(super) struct Scale {
    pub(super) days: i64,
    pub(super) chat_per_day: usize,
    pub(super) mail_per_day: usize,
    pub(super) bugs_per_day: usize,
    pub(super) support_per_day: usize,
    /// How many times the library's documents and files are played: once, or once a quarter
    /// in the large org, each named for its quarter (decision 0167).
    pub(super) library_periods: usize,
}

/// The working day, in the team's own time: 9 to 6, and quiet at weekends.
const DAY_STARTS: u8 = 9;
const DAY_ENDS: u8 = 18;

/// When the history happens: from `start` until `end`, in working days at `offset` from UTC.
#[derive(Debug, Clone, Copy)]
pub(super) struct Span {
    pub(super) start: OffsetDateTime,
    pub(super) end: OffsetDateTime,
    pub(super) offset: UtcOffset,
}

/// The timeline: acts in the order they happen, each referring only to earlier ones.
#[allow(
    clippy::too_many_lines,
    reason = "each kind of scene once, then each day's draw of them, then the order"
)]
pub(super) fn lay_out(
    script: &Script,
    team: &[Member],
    owner: Who,
    claude: Who,
    span: Span,
    scale: Scale,
    seed: u64,
) -> Vec<Timed> {
    let Span { start, end, offset } = span;
    let mut random = Random::new(seed);
    let mut out = Laying {
        script,
        team,
        owner,
        claude,
        start,
        end,
        acts: Vec::new(),
        filed: Vec::new(),
    };
    // Every scene at least once, on a working day, so the org shows each kind of conversation.
    // Not the first or last day, which are cut short by the start and by today.
    let (first, last) = (start.to_offset(offset).date(), end.to_offset(offset).date());
    let working: Vec<time::Date> = (0..scale.days)
        .map(|day| (start + Duration::days(day)).to_offset(offset).date())
        .filter(|d| *d > first && *d < last)
        .filter(|d| !matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday))
        .collect();
    for scene in &script.scenes {
        if let Some(&date) = random.pick(&working) {
            let at = working_time(&mut random, date, offset);
            out.chat(scene, at, &mut random);
        }
    }
    for scene in &script.mail {
        if let Some(&date) = random.pick(&working) {
            let at = working_time(&mut random, date, offset);
            out.mail(scene, at, &mut random);
        }
    }
    for scene in &script.bugs {
        if let Some(&date) = random.pick(&working) {
            let at = working_time(&mut random, date, offset);
            out.bug(scene, at, &mut random);
        }
    }
    // Tickets after the bugs, so that one reporting a bug can follow its fix.
    for scene in &script.support {
        if let Some(&date) = random.pick(&working) {
            let at = working_time(&mut random, date, offset);
            out.support(scene, at, &mut random);
        }
    }
    for held in &script.held {
        if let Some(&date) = random.pick(&working) {
            let at = working_time(&mut random, date, offset);
            out.held(held, at, &mut random);
        }
    }
    out.library(&working, offset, scale.library_periods, &mut random);
    for day in 0..scale.days {
        let date = (start + Duration::days(day)).to_offset(offset).date();
        let weekend = matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday);
        let (chat, mail, bugs, support) = if weekend {
            (usize::from(random.chance(30)), 0, 0, 0)
        } else {
            (
                vary(&mut random, scale.chat_per_day),
                vary(&mut random, scale.mail_per_day),
                vary(&mut random, scale.bugs_per_day),
                vary(&mut random, scale.support_per_day),
            )
        };
        for _ in 0..chat {
            if let Some(scene) = weighted(&mut random, &script.scenes, |s| s.weight) {
                let at = working_time(&mut random, date, offset);
                out.chat(scene, at, &mut random);
            }
        }
        for _ in 0..mail {
            if let Some(scene) = weighted(&mut random, &script.mail, |s| s.weight) {
                let at = working_time(&mut random, date, offset);
                out.mail(scene, at, &mut random);
            }
        }
        for _ in 0..bugs {
            if let Some(scene) = weighted(&mut random, &script.bugs, |s| s.weight) {
                let at = working_time(&mut random, date, offset);
                out.bug(scene, at, &mut random);
            }
        }
        for _ in 0..support {
            if let Some(scene) = weighted(&mut random, &script.support, |s| s.weight) {
                let at = working_time(&mut random, date, offset);
                out.support(scene, at, &mut random);
            }
        }
    }
    let mut acts = out.acts;
    // Stable, so that acts at the same moment keep the order they were laid out in.
    let mut order: Vec<usize> = (0..acts.len()).collect();
    order.sort_by_key(|&i| (acts[i].at, i));
    // Renumber the references to follow the new order.
    let mut new_index = vec![0; acts.len()];
    for (new, &old) in order.iter().enumerate() {
        new_index[old] = new;
    }
    for timed in &mut acts {
        renumber(&mut timed.act, &new_index);
    }
    let mut sorted: Vec<Option<Timed>> = acts.into_iter().map(Some).collect();
    order
        .iter()
        .filter_map(|&i| sorted.get_mut(i).and_then(Option::take))
        .collect()
}

/// Around `n`: between half and one and a half times it.
fn vary(random: &mut Random, n: usize) -> usize {
    let n = i64::try_from(n).unwrap_or(0);
    usize::try_from(random.between(n / 2, n + n / 2)).unwrap_or(0)
}

fn weighted<'a, T>(
    random: &mut Random,
    items: &'a [T],
    weight: impl Fn(&T) -> u32,
) -> Option<&'a T> {
    let total: u64 = items.iter().map(|i| u64::from(weight(i))).sum();
    if total == 0 {
        return None;
    }
    let mut at = random.next() % total;
    for item in items {
        let w = u64::from(weight(item));
        if at < w {
            return Some(item);
        }
        at -= w;
    }
    None
}

/// A time in the working day on `date`, leaving the last hour for the scene to unfold.
fn working_time(random: &mut Random, date: time::Date, offset: UtcOffset) -> OffsetDateTime {
    let minutes = random.between(0, i64::from(DAY_ENDS - DAY_STARTS - 1) * 60);
    let start = Time::from_hms(DAY_STARTS, 0, 0).unwrap_or(Time::MIDNIGHT);
    date.with_time(start)
        .assume_offset(offset)
        .to_offset(UtcOffset::UTC)
        + Duration::minutes(minutes)
}

fn renumber(act: &mut Act, new_index: &[usize]) {
    for r in act.refs_mut() {
        *r = new_index.get(*r).copied().unwrap_or(*r);
    }
}

/// A chat line: who, how, and what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Post,
    Reply,
    ReplyAlso,
}

fn chat_line(line: &str) -> anyhow::Result<(char, How, &str)> {
    let mut chars = line.chars();
    let slot = chars
        .next()
        .filter(char::is_ascii_uppercase)
        .with_context(|| format!("a line starts with its speaker, A to E: {line:?}"))?;
    let rest = chars.as_str();
    let (how, text) = if let Some(t) = rest.strip_prefix(">>") {
        (How::ReplyAlso, t)
    } else if let Some(t) = rest.strip_prefix('>') {
        (How::Reply, t)
    } else if let Some(t) = rest.strip_prefix(':') {
        (How::Post, t)
    } else {
        bail!("a line is `A: text`, `A> text` or `A>> text`: {line:?}");
    };
    Ok((slot, how, text.trim()))
}

/// What a mail step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step<'a> {
    /// Replies with this text.
    Reply(&'a str),
    /// Approves, declines, claims, marks done, or stars.
    Act(&'a str),
}

/// A mail step: who, and what they do.
fn mail_step(step: &str) -> anyhow::Result<(char, Step<'_>)> {
    let mut chars = step.chars();
    let slot = chars
        .next()
        .filter(char::is_ascii_uppercase)
        .with_context(|| format!("a step starts with who takes it: {step:?}"))?;
    let rest = chars.as_str();
    if let Some(text) = rest.strip_prefix(':') {
        return Ok((slot, Step::Reply(text.trim())));
    }
    let act = rest.trim();
    if !["approve", "decline", "claim", "done", "star"].contains(&act) {
        bail!("a step is `B: text`, or B and approve, decline, claim, done or star: {step:?}");
    }
    Ok((slot, Step::Act(act)))
}

/// What a bug step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BugStep<'a> {
    /// Gives the issue its severity, assignee and milestone.
    Triage,
    /// Moves it to this status.
    Status(&'a str),
    /// Comments on it.
    Comment(&'a str),
}

/// A bug step: who, and what they do.
fn bug_step(step: &str) -> anyhow::Result<(char, BugStep<'_>)> {
    let mut chars = step.chars();
    let slot = chars
        .next()
        .filter(|c| ['A', 'B', 'C', 'T'].contains(c))
        .with_context(|| format!("a bug step starts with A, B, C or T: {step:?}"))?;
    let rest = chars.as_str();
    if let Some(text) = rest.strip_prefix(':') {
        return Ok((slot, BugStep::Comment(text.trim())));
    }
    match rest.trim() {
        "triage" => Ok((slot, BugStep::Triage)),
        status @ ("open" | "progress" | "fixed" | "wontfix") => Ok((slot, BugStep::Status(status))),
        _ => bail!(
            "a bug step is `C: text`, `T triage`, or B and open, progress, fixed or wontfix: {step:?}"
        ),
    }
}

struct Laying<'a> {
    script: &'a Script,
    team: &'a [Member],
    owner: Who,
    claude: Who,
    start: OffsetDateTime,
    end: OffsetDateTime,
    acts: Vec<Timed>,
    /// The issues bug scenes filed, for the tickets that report them.
    filed: Vec<support::Filed>,
}

impl Laying<'_> {
    fn push(&mut self, at: OffsetDateTime, act: Act) -> Option<ActRef> {
        if at < self.start || at >= self.end {
            return None;
        }
        self.acts.push(Timed { at, act });
        Some(self.acts.len() - 1)
    }

    fn in_groups(&self, groups: &[String]) -> Vec<Who> {
        (0..self.team.len())
            .filter(|&w| {
                groups.iter().any(|g| g == "everyone")
                    || self.team[w].groups.iter().any(|g| groups.contains(g))
            })
            .collect()
    }

    fn first_name(&self, who: Who) -> &str {
        self.team[who]
            .name
            .split_whitespace()
            .next()
            .unwrap_or_default()
    }

    /// `text` with `@A` and `{A}` filled in for the cast, and `{word}` from the script's words.
    fn fill(&self, text: &str, cast: &BTreeMap<char, Who>, random: &mut Random) -> String {
        let mut out = text.to_owned();
        for (slot, &who) in cast {
            out = out.replace(&format!("@{slot}"), &format!("@{}", self.team[who].name));
            out = out.replace(&format!("{{{slot}}}"), self.first_name(who));
        }
        out = out.replace("{owner}", self.first_name(self.owner));
        for (word, choices) in &self.script.words {
            let key = format!("{{{word}}}");
            while out.contains(&key) {
                let choice = random.pick(choices).map_or("", String::as_str);
                out = out.replacen(&key, choice, 1);
            }
        }
        out
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one scene, line by line: its posts, replies, reactions, pins and edits"
    )]
    fn chat(&mut self, scene: &Scene, start: OffsetDateTime, random: &mut Random) {
        let slots = slots_in(scene.lines.iter().map(String::as_str));
        let (conversation, mut pool, audience) = match scene.place.as_str() {
            "direct" | "group-direct" => {
                let want = if scene.place == "direct" { 2 } else { 3 };
                let mut pool: Vec<Who> = if scene.cast.is_empty() {
                    (0..self.team.len()).collect()
                } else {
                    self.in_groups(&scene.cast)
                };
                random.shuffle(&mut pool);
                // The owner is in a fair share of direct conversations.
                if random.chance(40) && !pool.contains(&self.owner) {
                    pool.insert(0, self.owner);
                }
                pool.truncate(want.max(slots.len()));
                let mut people = pool.clone();
                people.sort_unstable();
                let audience = pool.clone();
                (Conversation::Direct(people), pool, audience)
            }
            channel => {
                let Some(decl) = self.script.channels.iter().find(|c| c.name == channel) else {
                    return;
                };
                let audience = self.in_groups(&decl.groups);
                let mut members = audience.clone();
                // Only its maker posts in an announcement channel.
                if decl.kind == "announcement" {
                    let maker = if decl.by == "owner" {
                        Some(self.owner)
                    } else {
                        self.team.iter().position(|m| m.slot == decl.by)
                    };
                    members = maker.into_iter().collect();
                }
                let pool: Vec<Who> = if scene.cast.is_empty() {
                    members
                } else {
                    let cast = self.in_groups(&scene.cast);
                    members.into_iter().filter(|w| cast.contains(w)).collect()
                };
                let mut pool = pool;
                random.shuffle(&mut pool);
                (Conversation::Channel(channel.to_owned()), pool, audience)
            }
        };
        // Parts the scene gives the Owner or Claude come first, out of the pool.
        let mut cast: BTreeMap<char, Who> = BTreeMap::new();
        for (slot, who) in &scene.fixed {
            let who = if who == "owner" {
                self.owner
            } else {
                self.claude
            };
            if !pool.contains(&who) {
                return;
            }
            pool.retain(|w| *w != who);
            cast.insert(*slot, who);
        }
        let open: Vec<char> = slots
            .iter()
            .copied()
            .filter(|s| !cast.contains_key(s))
            .collect();
        if pool.len() < open.len() {
            return;
        }
        cast.extend(open.iter().copied().zip(pool.iter().copied()));
        let mut at = start;
        let mut lines: Vec<Option<ActRef>> = Vec::new();
        let mut root: Option<ActRef> = None;
        for line in &scene.lines {
            let Ok((slot, how, text)) = chat_line(line) else {
                continue;
            };
            let Some(&by) = cast.get(&slot) else {
                continue;
            };
            let text = self.fill(text, &cast, random);
            let thread = if how == How::Post { None } else { root };
            let made = self.push(
                at,
                Act::Post {
                    by,
                    conversation: conversation.clone(),
                    text,
                    thread,
                    also_in_channel: how == How::ReplyAlso,
                },
            );
            if root.is_none() && how == How::Post {
                root = made;
            }
            lines.push(made);
            at +=
                Duration::minutes(random.between(1, 14)) + Duration::seconds(random.between(0, 59));
        }
        for reaction in &scene.react {
            let mut parts = reaction.split_whitespace();
            let (Some(who), Some(line), Some(emoji)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Some(Some(message)) = line.parse::<usize>().ok().and_then(|l| lines.get(l)) else {
                continue;
            };
            let reactors: Vec<Who> = if who == "*" {
                let mut everyone = audience.clone();
                random.shuffle(&mut everyone);
                everyone.truncate(random.below(4) + 2);
                everyone
            } else {
                who.chars()
                    .next()
                    .and_then(|c| cast.get(&c))
                    .copied()
                    .into_iter()
                    .collect()
            };
            for by in reactors {
                let when = at + Duration::minutes(random.between(0, 90));
                self.push(
                    when,
                    Act::React {
                        by,
                        message: *message,
                        emoji: emoji.to_owned(),
                    },
                );
            }
        }
        if let Some(Some(message)) = scene.pin.and_then(|l| lines.get(l)) {
            let by = cast.values().next().copied().unwrap_or(self.owner);
            self.push(
                at + Duration::minutes(5),
                Act::Pin {
                    by,
                    message: *message,
                },
            );
        }
        if let Some((line, text)) = &scene.edit
            && let (Some(Some(message)), Some(source)) = (lines.get(*line), scene.lines.get(*line))
            && let Ok((slot, _, _)) = chat_line(source)
            && let Some(&by) = cast.get(&slot)
        {
            let text = self.fill(text, &cast, random);
            self.push(
                at + Duration::minutes(3),
                Act::Edit {
                    by,
                    message: *message,
                    text,
                },
            );
        }
    }

    /// The milestone a bug triaged at `at` goes in: the next one due, if any is.
    fn milestone_at(&self, at: OffsetDateTime) -> Option<String> {
        let today = self.end.date();
        self.script
            .issues
            .milestones
            .iter()
            .map(|m| (today + Duration::days(m.due_days), &m.name))
            .filter(|(due, _)| *due >= at.date())
            .min()
            .map(|(_, name)| name.clone())
    }

    /// A bug, filed and then worked on over the days after.
    fn bug(&mut self, scene: &BugScene, start: OffsetDateTime, random: &mut Random) {
        let Some(triager) = self
            .team
            .iter()
            .position(|m| m.slot == self.script.issues.by)
        else {
            return;
        };
        let mut cast: BTreeMap<char, Who> = BTreeMap::from([('T', triager)]);
        let mut taken = vec![triager];
        for (slot, spec) in [
            ('A', scene.from.as_str()),
            ('B', &scene.assign),
            ('C', "Engineering"),
        ] {
            let Some(who) = self.cast_one(spec, &taken, random) else {
                return;
            };
            taken.push(who);
            cast.insert(slot, who);
        }
        let (Some(&reporter), Some(&assignee)) = (cast.get(&'A'), cast.get(&'B')) else {
            return;
        };
        let title = self.fill(&scene.title, &cast, random);
        let text = self.fill(&scene.text, &cast, random);
        let Some(issue) = self.push(
            start,
            Act::FileIssue {
                by: reporter,
                title,
                text,
                component: scene.component.clone(),
            },
        ) else {
            return;
        };
        self.filed.push(support::Filed {
            title: scene.title.clone(),
            issue,
            at: start,
            fixed: None,
        });
        let filed = self.filed.len() - 1;
        let mut at = start;
        for step in &scene.then {
            let Ok((slot, what)) = bug_step(step) else {
                continue;
            };
            let Some(&by) = cast.get(&slot) else {
                continue;
            };
            // Bugs are worked on over hours, often days.
            at += if random.chance(40) {
                Duration::hours(random.between(18, 70))
            } else {
                Duration::minutes(random.between(30, 360))
            };
            let act = match what {
                BugStep::Triage => Act::Triage {
                    by,
                    issue,
                    severity: scene.severity.clone(),
                    assignee,
                    milestone: self.milestone_at(at),
                },
                BugStep::Status(status) => Act::IssueStatus {
                    by,
                    issue,
                    status: status.to_owned(),
                },
                BugStep::Comment(text) => Act::IssueComment {
                    by,
                    issue,
                    text: self.fill(text, &cast, random),
                },
            };
            let fixing = what == BugStep::Status("fixed");
            if self.push(at, act).is_some()
                && fixing
                && let Some(f) = self.filed.get_mut(filed)
            {
                f.fixed = Some(at);
            }
        }
    }

    /// One person for a recipient that names a group's member, not yet cast.
    fn cast_one(&self, spec: &str, cast: &[Who], random: &mut Random) -> Option<Who> {
        let pool: Vec<Who> = match spec {
            "owner" => vec![self.owner],
            "claude" => vec![self.claude],
            "anyone" => (0..self.team.len()).collect(),
            group => self.in_groups(&[group.to_owned()]),
        };
        let free: Vec<Who> = pool.into_iter().filter(|w| !cast.contains(w)).collect();
        random.pick(&free).copied()
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one scenario, step by step: who answers, from which mailbox, and what they do"
    )]
    fn mail(&mut self, scene: &MailScene, start: OffsetDateTime, random: &mut Random) {
        let mut cast: Vec<Who> = Vec::new();
        let Some(sender) = self.cast_one(&scene.from, &cast, random) else {
            return;
        };
        cast.push(sender);
        let mut mailbox: Option<&MailboxDecl> = None;
        let mut lists: [Vec<Address>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for (list, specs) in lists.iter_mut().zip([&scene.to, &scene.cc, &scene.bcc]) {
            for spec in specs {
                if let Some(address) = spec.strip_prefix('@') {
                    mailbox = self.script.mailboxes.iter().find(|m| m.address == address);
                    list.push(Address::Mailbox(address.to_owned()));
                } else if let Some(group) = spec.strip_prefix("group:") {
                    list.push(Address::Group(group.to_owned()));
                } else {
                    let Some(who) = self.cast_one(spec, &cast, random) else {
                        return;
                    };
                    cast.push(who);
                    list.push(Address::Person(who));
                }
            }
        }
        // Then members of the groups written to, who may answer too.
        let mut answering: Vec<Who> = lists
            .iter()
            .flatten()
            .filter_map(|a| match a {
                Address::Group(g) => Some(g.clone()),
                _ => None,
            })
            .flat_map(|g| self.in_groups(&[g]))
            .filter(|w| !cast.contains(w))
            .collect();
        answering.sort_unstable();
        answering.dedup();
        random.shuffle(&mut answering);
        cast.extend(answering);
        let mut slots: BTreeMap<char, Who> = ('A'..='L').zip(cast.iter().copied()).collect();
        if let Some(m) = mailbox {
            let members: Vec<Who> = self
                .in_groups(std::slice::from_ref(&m.group))
                .into_iter()
                .filter(|w| *w != sender)
                .collect();
            if let Some(&member) = random.pick(&members) {
                slots.insert('M', member);
            }
        }
        let [to, cc, bcc] = lists;
        let subject = self.fill(&scene.subject, &slots, random);
        let text = self.fill(&scene.text, &slots, random);
        let first = self.push(
            start,
            Act::Send(Box::new(Send {
                by: sender,
                from: None,
                to: to.clone(),
                cc: cc.clone(),
                bcc: bcc.clone(),
                subject: subject.clone(),
                text,
                reply_to: None,
                approval: scene.approval,
                respond_by: scene.respond_days.map(|d| start + Duration::days(d)),
                importance: scene.importance.clone(),
            })),
        );
        let Some(first) = first else {
            return;
        };
        // Who is on the conversation, as each reply addresses it: the people and lists
        // written to, without the Bcc.
        let mut on: Vec<Address> = vec![Address::Person(sender)];
        on.extend(to.iter().chain(&cc).cloned());
        let mut latest = first;
        let mut at = start;
        let mut read_by: Vec<Who> = Vec::new();
        for step in &scene.then {
            let Ok((slot, what)) = mail_step(step) else {
                continue;
            };
            let Some(&by) = slots.get(&slot) else {
                continue;
            };
            // Mail is answered over hours, sometimes days.
            at += if random.chance(25) {
                Duration::hours(random.between(18, 52))
            } else {
                Duration::minutes(random.between(20, 300))
            };
            if !read_by.contains(&by) && by != sender {
                read_by.push(by);
                self.push(
                    at - Duration::minutes(2),
                    Act::ReadMail { by, item: latest },
                );
            }
            let answered_from = (slot == 'M')
                .then(|| mailbox.map(|m| m.address.clone()))
                .flatten();
            let made = match what {
                Step::Reply(text) => {
                    let text = self.fill(text, &slots, random);
                    let me = Address::Person(by);
                    let own = answered_from.clone().map(Address::Mailbox);
                    let recipients: Vec<Address> = on
                        .iter()
                        .filter(|a| **a != me && Some(*a) != own.as_ref())
                        .cloned()
                        .collect();
                    self.push(
                        at,
                        Act::Send(Box::new(Send {
                            by,
                            from: answered_from.clone(),
                            to: recipients,
                            cc: Vec::new(),
                            bcc: Vec::new(),
                            subject: re(&subject),
                            text,
                            reply_to: Some(latest),
                            approval: false,
                            respond_by: None,
                            importance: None,
                        })),
                    )
                }
                Step::Act(act @ ("approve" | "decline")) => self.push(
                    at,
                    Act::Decide {
                        by,
                        item: first,
                        approve: act == "approve",
                    },
                ),
                Step::Act(act @ ("claim" | "done")) => {
                    let Some(m) = mailbox else {
                        continue;
                    };
                    let mailbox = m.address.clone();
                    if act == "claim" {
                        self.push(
                            at,
                            Act::Claim {
                                by,
                                item: first,
                                mailbox,
                            },
                        )
                    } else {
                        self.push(
                            at,
                            Act::Done {
                                by,
                                item: first,
                                mailbox,
                            },
                        )
                    }
                }
                Step::Act(_) => self.push(at, Act::Star { by, item: latest }),
            };
            match (made, what) {
                (None, _) => break,
                (Some(item), Step::Reply(_)) => latest = item,
                _ => {}
            }
        }
    }
}

/// The speakers a scene's lines use, in order of first appearance.
fn slots_in<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<char> {
    let mut slots: Vec<char> = Vec::new();
    for line in lines {
        let mut chars = line.chars().peekable();
        if let Some(c) = chars.next()
            && c.is_ascii_uppercase()
            && !slots.contains(&c)
        {
            slots.push(c);
        }
        // Mentioned and named people are cast too.
        let bytes: Vec<char> = line.chars().collect();
        for pair in bytes.windows(2) {
            if (pair[0] == '@' || pair[0] == '{')
                && pair[1].is_ascii_uppercase()
                && !slots.contains(&pair[1])
            {
                slots.push(pair[1]);
            }
        }
    }
    slots.sort_unstable();
    slots
}

/// A subject with `Re:` once.
pub(super) fn re(subject: &str) -> String {
    if subject.to_lowercase().starts_with("re:") {
        subject.to_owned()
    } else {
        format!("Re: {subject}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = include_str!("team.toml");

    fn team(script: &Script) -> Vec<Member> {
        let mut team: Vec<Member> = script
            .people
            .iter()
            .map(|p| Member {
                name: p.name.clone(),
                slot: p.name.clone(),
                groups: p.groups.clone(),
            })
            .collect();
        team.push(Member {
            name: "Owen Owner".into(),
            slot: "Owen Owner".into(),
            groups: script.owner.groups.clone(),
        });
        team.push(Member {
            name: "Claude".into(),
            slot: "Claude".into(),
            groups: script.claude.groups.clone(),
        });
        team
    }

    #[test]
    fn the_script_parses_and_its_lines_are_well_formed() {
        let script = Script::parse(SCRIPT).unwrap();
        assert!(script.scenes.len() >= 40);
        assert!(script.mail.len() >= 30);
        assert!(script.bugs.len() >= 20);
    }

    #[test]
    fn the_timeline_refers_only_back_and_ends_by_today() {
        let script = Script::parse(SCRIPT).unwrap();
        let team = team(&script);
        let end = OffsetDateTime::UNIX_EPOCH + Duration::days(20_500);
        let start = end - Duration::days(90);
        let scale = Scale {
            days: 90,
            chat_per_day: 6,
            mail_per_day: 5,
            bugs_per_day: 1,
            support_per_day: 2,
            library_periods: 1,
        };
        let owner = team.len() - 2;
        let timeline = lay_out(
            &script,
            &team,
            owner,
            owner + 1,
            Span {
                start,
                end,
                offset: UtcOffset::from_hms(-5, 0, 0).unwrap(),
            },
            scale,
            1,
        );
        let posts = timeline
            .iter()
            .filter(|t| matches!(t.act, Act::Post { .. }))
            .count();
        let threads = timeline
            .iter()
            .filter(|t| matches!(&t.act, Act::Send(s) if s.reply_to.is_none()))
            .count();
        assert!((1_200..=3_200).contains(&posts), "{posts} messages");
        assert!(
            (180..=450).contains(&threads),
            "{threads} mail conversations"
        );
        let bugs = timeline
            .iter()
            .filter(|t| matches!(t.act, Act::FileIssue { .. }))
            .count();
        assert!((40..=110).contains(&bugs), "{bugs} bugs");
        // Triage puts bugs in the milestone next due, and none after the last.
        assert!(timeline.iter().any(|t| matches!(
            &t.act,
            Act::Triage {
                milestone: Some(_),
                ..
            }
        )));
        for (i, timed) in timeline.iter().enumerate() {
            assert!(timed.at >= start && timed.at < end);
            if i > 0 {
                assert!(timeline[i - 1].at <= timed.at);
            }
            let refs: Vec<usize> = timed
                .act
                .clone()
                .refs_mut()
                .into_iter()
                .map(|r| *r)
                .collect();
            assert!(refs.iter().all(|&r| r < i), "act {i} refers forward");
        }
        // The same seed lays out the same timeline.
        let again = lay_out(
            &script,
            &team,
            owner,
            owner + 1,
            Span {
                start,
                end,
                offset: UtcOffset::from_hms(-5, 0, 0).unwrap(),
            },
            scale,
            1,
        );
        assert_eq!(timeline.len(), again.len());
    }

    #[test]
    fn documents_and_files_are_whole_whatever_the_day() {
        // A document's steps are hours and days apart, and a file's versions days apart. One
        // begun near the end of the history used to lose whatever fell after today: on some
        // days the org had a comment's thread that nobody resolved, or a file never updated.
        let script = Script::parse(SCRIPT).unwrap();
        let team = team(&script);
        let owner = team.len() - 2;
        let scale = Scale {
            days: 90,
            chat_per_day: 6,
            mail_per_day: 5,
            bugs_per_day: 1,
            support_per_day: 2,
            library_periods: 1,
        };
        let steps: usize = script.documents.iter().map(|d| d.then.len()).sum();
        let versions: usize = script.files.iter().map(|f| f.versions.len()).sum();
        let checked_out = script.files.iter().filter(|f| f.checked_out).count();
        for seed in [1, 0xC01D_11FE] {
            for hours in (0..21 * 24).step_by(7) {
                let end =
                    OffsetDateTime::UNIX_EPOCH + Duration::days(20_500) + Duration::hours(hours);
                let timeline = lay_out(
                    &script,
                    &team,
                    owner,
                    owner + 1,
                    Span {
                        start: end - Duration::days(90),
                        end,
                        offset: UtcOffset::from_hms(-5, 0, 0).unwrap(),
                    },
                    scale,
                    seed,
                );
                let count =
                    |want: fn(&Act) -> bool| timeline.iter().filter(|t| want(&t.act)).count();
                let when = format!("ending {end}, seed {seed}");
                assert_eq!(
                    count(|a| matches!(a, Act::Document(_))),
                    script.documents.len(),
                    "documents, {when}"
                );
                assert_eq!(
                    count(|a| matches!(a, Act::DocEdit { .. })),
                    steps,
                    "steps, {when}"
                );
                assert_eq!(
                    count(|a| matches!(a, Act::Upload { .. })),
                    script.files.len(),
                    "files, {when}"
                );
                assert_eq!(
                    count(|a| matches!(a, Act::NewVersion { .. })),
                    versions,
                    "versions, {when}"
                );
                assert_eq!(
                    count(|a| matches!(a, Act::CheckOut { .. })),
                    checked_out,
                    "check-outs, {when}"
                );
            }
        }
    }

    #[test]
    fn the_large_library_grows_each_quarter() {
        // Over two years, Docs and Files are played once a quarter, each named for its quarter,
        // so no two documents share a title (decision 0167).
        let script = Script::parse(SCRIPT).unwrap();
        let team = team(&script);
        let owner = team.len() - 2;
        let end = OffsetDateTime::UNIX_EPOCH + Duration::days(20_500);
        let timeline = lay_out(
            &script,
            &team,
            owner,
            owner + 1,
            Span {
                start: end - Duration::days(730),
                end,
                offset: UtcOffset::from_hms(-5, 0, 0).unwrap(),
            },
            Scale {
                days: 730,
                chat_per_day: 0,
                mail_per_day: 0,
                bugs_per_day: 0,
                support_per_day: 0,
                library_periods: 8,
            },
            1,
        );
        let titles: Vec<&str> = timeline
            .iter()
            .filter_map(|t| match &t.act {
                Act::Document(d) => Some(d.title.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            titles.len() >= script.documents.len() * 6,
            "{} documents",
            titles.len()
        );
        let unique: std::collections::BTreeSet<&str> = titles.iter().copied().collect();
        assert_eq!(unique.len(), titles.len(), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains(", Q")), "{titles:?}");
        let uploads = timeline
            .iter()
            .filter(|t| matches!(t.act, Act::Upload { .. }))
            .count();
        assert!(uploads >= script.files.len() * 6, "{uploads} files");
    }

    #[test]
    fn subjects_get_re_once() {
        assert_eq!(re("Budget"), "Re: Budget");
        assert_eq!(re("Re: Budget"), "Re: Budget");
    }
}
