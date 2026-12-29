//! Carrying the timeline out: each act at its time, by its person, through their own client
//! (decision 0071). Then the Owner's state as of today: what they have read, filed and
//! labelled, a draft and a scheduled mail.
//!
//! Support from outside is played in [`support`], and Docs and Files in [`library`].

mod library;
mod support;

use std::collections::BTreeMap;

use scribant_client_core::Account;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::Composed;
use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, Weekday};

use super::World;
use super::plan::{Act, Address, Conversation, Script, Send, Timed};
use super::progress::SavedPlayer;
use super::random::Random;
use super::team::{CHAT, Team, settle_all};

pub(super) struct Player<'a> {
    world: &'a World,
    team: &'a Team,
    /// What each act made, by its place in the timeline: a message's or an item's id.
    made: Vec<Option<String>>,
    /// Direct conversations by their sorted people.
    directs: BTreeMap<Vec<usize>, String>,
    /// Messages posted in a conversation, not in a thread: (conversation, message, when).
    posted: Vec<(String, String, OffsetDateTime)>,
    /// Why the server refused the changes it refused, which are left out.
    pub(super) refused: Vec<String>,
    /// Each issue's version as the last person to change it left it: whoever acts on it next
    /// waits until their own device holds it, so their change is not made on an older one.
    issues: BTreeMap<String, u64>,
    /// Mail from outside found so far, and each support item's conversation, by item.
    conversations: BTreeMap<String, String>,
    /// Each document as the last person to change it left it, as Rich Text: whoever works on
    /// it next waits until their device holds it.
    documents: BTreeMap<String, serde_json::Value>,
    /// Each file's newest version number.
    versions: BTreeMap<String, u64>,
    /// Whether the Owner's state as of today has been set for this team.
    finished: bool,
}

impl<'a> Player<'a> {
    pub(super) const fn new(world: &'a World, team: &'a Team) -> Self {
        Self {
            world,
            team,
            made: Vec::new(),
            directs: BTreeMap::new(),
            posted: Vec::new(),
            refused: Vec::new(),
            issues: BTreeMap::new(),
            conversations: BTreeMap::new(),
            documents: BTreeMap::new(),
            versions: BTreeMap::new(),
            finished: false,
        }
    }

    /// The team's player as saved, to go on from where it stopped (decision 0170).
    pub(super) fn resume(
        world: &'a World,
        team: &'a Team,
        saved: SavedPlayer,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            world,
            team,
            made: saved.made,
            directs: saved.directs.into_iter().collect(),
            posted: saved
                .posted
                .into_iter()
                .map(|(c, m, at)| {
                    Ok((
                        c,
                        m,
                        OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1000)?,
                    ))
                })
                .collect::<anyhow::Result<_>>()?,
            refused: saved.refused,
            issues: saved.issues,
            conversations: saved.conversations,
            documents: saved.documents,
            versions: saved.versions,
            finished: saved.finished,
        })
    }

    /// What to save to go on from here.
    pub(super) fn saved(&self) -> anyhow::Result<SavedPlayer> {
        Ok(SavedPlayer {
            made: self.made.clone(),
            directs: self
                .directs
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            posted: self
                .posted
                .iter()
                .map(|(c, m, at)| {
                    Ok((
                        c.clone(),
                        m.clone(),
                        i64::try_from(at.unix_timestamp_nanos() / 1000)?,
                    ))
                })
                .collect::<anyhow::Result<_>>()?,
            refused: self.refused.clone(),
            issues: self.issues.clone(),
            conversations: self.conversations.clone(),
            documents: self.documents.clone(),
            versions: self.versions.clone(),
            finished: self.finished,
        })
    }

    /// Plays the timeline's acts up to `until`, from where it was left. Each moves the clock on
    /// to its time if it is behind, so an act may happen a little later than laid out when
    /// other teams play at once, never before one played before it (decision 0167). It stops
    /// between acts when the build is stopping.
    ///
    /// An act that fails is counted as played, having made nothing: its change may have
    /// reached the server, so a build that goes on does not make it again (decision 0170).
    pub(super) async fn play_until(
        &mut self,
        timeline: &[Timed],
        until: OffsetDateTime,
    ) -> anyhow::Result<()> {
        while let Some(timed) = timeline.get(self.made.len()) {
            if timed.at > until || self.world.stopping() {
                break;
            }
            self.world.move_to(timed.at).await?;
            match self.act(&timed.act, timed.at).await {
                Ok(made) => self.made.push(made),
                Err(error) => {
                    self.made.push(None);
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// How many of the timeline's acts have been played.
    pub(super) const fn played(&self) -> usize {
        self.made.len()
    }

    fn made(&self, act: usize) -> Option<&str> {
        self.made.get(act).and_then(Option::as_deref)
    }

    fn principal(&self, address: &Address) -> Option<String> {
        match address {
            Address::Person(w) => self.team.people.get(*w).map(|p| p.id.clone()),
            Address::Group(g) => self.team.groups.get(g).cloned(),
            Address::Mailbox(a) => self.team.mailboxes.get(a).map(|m| m.audience.clone()),
        }
    }

    /// Does `act`, waits for the server's answer, and returns what it made.
    #[allow(clippy::too_many_lines, reason = "one arm for each kind of act")]
    async fn act(&mut self, act: &Act, at: OffsetDateTime) -> anyhow::Result<Option<String>> {
        let by = act.by();
        let Some(person) = self.team.people.get(by) else {
            return Ok(None);
        };
        let account = &person.account;
        let made = match act {
            Act::Post {
                conversation,
                text,
                thread,
                also_in_channel,
                ..
            } => {
                let Some(place) = self.place(by, conversation).await? else {
                    return Ok(None);
                };
                let body = self.team.body(text)?;
                if let Some(root) = thread {
                    let Some(root) = self.made(*root).map(str::to_owned) else {
                        return Ok(None);
                    };
                    Some(
                        account
                            .post_message(&root, body, &[], *also_in_channel)
                            .await?,
                    )
                } else {
                    let id = account.post_message(&place, body, &[], false).await?;
                    self.posted.push((place, id.clone(), at));
                    Some(id)
                }
            }
            Act::Edit { message, text, .. } => {
                let Some(message) = self.made(*message) else {
                    return Ok(None);
                };
                account
                    .edit_message(message, self.team.body(text)?, None)
                    .await?;
                None
            }
            Act::React { message, emoji, .. } => {
                let Some(message) = self.made(*message) else {
                    return Ok(None);
                };
                account.react(message, emoji, true).await?;
                None
            }
            Act::Pin { message, .. } => {
                let Some(message) = self.made(*message) else {
                    return Ok(None);
                };
                account.pin(message, true).await?;
                None
            }
            Act::Send(send) => self.send(send).await?,
            Act::ReadMail { item, .. } => {
                let Some(item) = self.made(*item) else {
                    return Ok(None);
                };
                account.mark_mail_read(&[item.to_owned()], true).await?;
                None
            }
            Act::Decide { item, approve, .. } => {
                let Some(item) = self.made(*item) else {
                    return Ok(None);
                };
                account.decide_mail(item, *approve).await?;
                None
            }
            Act::Claim { item, mailbox, .. } | Act::Done { item, mailbox, .. } => {
                let (Some(item), Some(mailbox)) =
                    (self.made(*item), self.team.mailboxes.get(mailbox))
                else {
                    return Ok(None);
                };
                if matches!(act, Act::Claim { .. }) {
                    account.claim_mail(item, &mailbox.id, true).await?;
                } else {
                    account.mail_done(item, &mailbox.id, true).await?;
                }
                None
            }
            Act::Star { item, .. } => {
                let Some(item) = self.made(*item) else {
                    return Ok(None);
                };
                account.star_mail(item, true).await?;
                None
            }
            Act::FileIssue {
                title,
                text,
                component,
                ..
            } => {
                let mut fields = json!({ "title": self.team.naming.text(title), "description": self.team.body(text)? });
                if let Some(component) = component {
                    fields["component"] = json!(component);
                }
                Some(account.file_issue(&self.team.issue_list, &fields).await?)
            }
            Act::Triage {
                issue,
                severity,
                assignee,
                milestone,
                ..
            } => {
                let (Some(issue), Some(assignee)) =
                    (self.made(*issue), self.team.people.get(*assignee))
                else {
                    return Ok(None);
                };
                self.caught_up(account, issue).await?;
                let mut fields = json!({ "severity": severity, "assignee": assignee.id });
                if let Some(id) = milestone.as_ref().and_then(|m| self.team.milestones.get(m)) {
                    fields["milestone"] = json!(id);
                }
                account.update_issue(issue, &fields).await?;
                None
            }
            Act::IssueStatus { issue, status, .. } => {
                let Some(issue) = self.made(*issue) else {
                    return Ok(None);
                };
                self.caught_up(account, issue).await?;
                account.set_issue_status(issue, status).await?;
                None
            }
            Act::IssueComment { issue, text, .. } => {
                let Some(issue) = self.made(*issue) else {
                    return Ok(None);
                };
                account
                    .post_issue_comment(issue, self.team.body(text)?, &[])
                    .await?;
                None
            }
            Act::WriteIn(_)
            | Act::Answer { .. }
            | Act::SetTicket { .. }
            | Act::LinkTicket { .. }
            | Act::Release { .. } => self.support(act, at).await?,
            Act::Folder { .. }
            | Act::Document(_)
            | Act::DocEdit { .. }
            | Act::Upload { .. }
            | Act::NewVersion { .. }
            | Act::CheckOut { .. } => self.library(act, at).await?,
        };
        let label = match act {
            Act::Post {
                thread: Some(_), ..
            } => "reply in a thread",
            Act::Post { .. } => "post",
            Act::Edit { .. } => "edit",
            Act::React { .. } => "react",
            Act::Pin { .. } => "pin",
            Act::Send(send) if send.reply_to.is_some() => "reply to mail",
            Act::Send(_) => "send mail",
            Act::ReadMail { .. } => "read mail",
            Act::Decide { .. } => "decide",
            Act::Claim { .. } => "claim",
            Act::Done { .. } => "mark done",
            Act::Star { .. } => "star mail",
            Act::FileIssue { .. } => "file an issue",
            Act::Triage { .. } => "triage an issue",
            Act::IssueStatus { .. } => "move an issue",
            Act::IssueComment { .. } => "comment on an issue",
            Act::WriteIn(w) if w.held => "spam from outside",
            Act::WriteIn(_) => "mail from outside",
            Act::Answer { note: true, .. } => "write an internal note",
            Act::Answer { .. } => "answer a customer",
            Act::SetTicket { .. } => "change a ticket",
            Act::LinkTicket { .. } => "link a ticket to an issue",
            Act::Release { .. } => "let held mail through",
            Act::Folder { .. } => "make a folder",
            Act::Document(_) => "make a document",
            Act::DocEdit { .. } => "work on a document",
            Act::Upload { .. } => "upload a file",
            Act::NewVersion { .. } => "upload a new version",
            Act::CheckOut { .. } => "check a file out",
        };
        for why in settle_all(account).await? {
            self.refused.push(format!("{label}: {why}"));
        }
        // The issue as this act left it, which the next person to act on it waits for.
        let changed = match act {
            Act::FileIssue { .. } => made.clone(),
            Act::Triage { issue, .. } | Act::IssueStatus { issue, .. } => {
                self.made(*issue).map(str::to_owned)
            }
            _ => None,
        };
        if let Some(issue) = changed
            && let Some(object) = account.object(&issue).await?
        {
            self.issues.insert(issue, object.version);
        }
        Ok(made)
    }

    /// Waits until `account`'s device holds `issue` as the last person to change it left it.
    async fn caught_up(&self, account: &Account, issue: &str) -> anyhow::Result<()> {
        let Some(&wanted) = self.issues.get(issue) else {
            return Ok(());
        };
        let deadline = tokio::time::Instant::now() + super::PATIENCE;
        loop {
            if account
                .object(issue)
                .await?
                .is_some_and(|o| o.version >= wanted)
            {
                return Ok(());
            }
            if tokio::time::Instant::now() > deadline {
                anyhow::bail!("a device never received version {wanted} of issue {issue}");
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    /// The conversation's id: a channel's, or a direct conversation's, opened by `by` the first
    /// time it is needed.
    async fn place(
        &mut self,
        by: usize,
        conversation: &Conversation,
    ) -> anyhow::Result<Option<String>> {
        match conversation {
            Conversation::Channel(name) => Ok(self.team.channels.get(name).cloned()),
            Conversation::Direct(people) => {
                if let Some(id) = self.directs.get(people) {
                    return Ok(Some(id.clone()));
                }
                let others: Vec<String> = people
                    .iter()
                    .filter(|&&w| w != by)
                    .filter_map(|&w| self.team.people.get(w).map(|p| p.id.clone()))
                    .collect();
                let id = scribant_client_core::chat::new_id();
                let account = &self.team.people[by].account;
                account
                    .act(
                        CHAT,
                        "direct.open",
                        None,
                        json!({ "id": id, "participants": others }),
                    )
                    .await?;
                let refused = settle_all(account).await?;
                let failed = !refused.is_empty();
                self.refused.extend(refused);
                if failed {
                    return Ok(None);
                }
                // The server keeps one conversation for a set of people, and answers with it
                // when there is one already, made under another id: the Owner and Claude play
                // in every team, and another team may have opened theirs first. The others
                // post in it by its own id.
                let id = moved_to(account, &id).await?;
                self.directs.insert(people.clone(), id.clone());
                Ok(Some(id))
            }
        }
    }

    async fn send(&self, send: &Send) -> anyhow::Result<Option<String>> {
        let person = &self.team.people[send.by];
        let list = |addresses: &[Address]| -> Vec<String> {
            let mut out: Vec<String> = addresses
                .iter()
                .filter_map(|a| self.principal(a))
                .filter(|p| *p != person.id)
                .collect();
            out.dedup();
            out
        };
        let reply_to = match send.reply_to {
            Some(r) => match self.made(r) {
                Some(id) => Some(id.to_owned()),
                None => return Ok(None),
            },
            None => None,
        };
        let from = match &send.from {
            Some(address) => match self.team.mailboxes.get(address) {
                Some(m) => Some(m.id.clone()),
                None => return Ok(None),
            },
            None => None,
        };
        let to = list(&send.to);
        if to.is_empty() {
            return Ok(None);
        }
        let mail = Composed {
            from,
            subject: self.team.naming.text(&send.subject),
            body: Some(self.team.body(&send.text)?),
            to,
            cc: list(&send.cc),
            bcc: list(&send.bcc),
            reply_to,
            forwarded: None,
            importance: send.importance.clone(),
            respond_by: send.respond_by.map(|t| t.format(&Rfc3339)).transpose()?,
            approval: send.approval,
            note: false,
            attachments: Vec::new(),
        };
        Ok(Some(person.account.send_mail(None, &mail).await?))
    }

    /// The Owner's state as of `today`, once for the team: a build that goes on after it was
    /// set does not set it again.
    pub(super) async fn finish(
        &mut self,
        script: &Script,
        timeline: &[Timed],
        today: OffsetDateTime,
        scheduled_after: OffsetDateTime,
    ) -> anyhow::Result<()> {
        if self.finished {
            return Ok(());
        }
        self.finish_state(script, timeline, today, scheduled_after)
            .await?;
        self.finished = true;
        Ok(())
    }

    /// The Owner's state as of `today`: chat read up to two days ago, older mail read and much
    /// of it filed, a few labels and stars, starred channels, a draft, and a mail scheduled for
    /// the Monday after `scheduled_after`, which is still to come when the org is handed over.
    #[allow(
        clippy::too_many_lines,
        reason = "the Owner's state, step by step: chat, then mail, then the draft and the schedule"
    )]
    async fn finish_state(
        &mut self,
        script: &Script,
        timeline: &[Timed],
        today: OffsetDateTime,
        scheduled_after: OffsetDateTime,
    ) -> anyhow::Result<()> {
        let team = self.team;
        let owner = &team.people[team.owner];
        let account = &owner.account;
        let mut random = Random::new(0x0F1A_7C0D);
        let read_until = today - Duration::days(2);

        // Chat: each conversation read through its last message before two days ago.
        let mut last: BTreeMap<&str, (&str, OffsetDateTime)> = BTreeMap::new();
        for (conversation, message, at) in &self.posted {
            if *at <= read_until {
                last.insert(conversation, (message, *at));
            }
        }
        let mine: Vec<&String> = team
            .channels
            .iter()
            .filter(|(name, _)| {
                script.channels.iter().any(|c| {
                    &c.name == *name
                        && c.groups
                            .iter()
                            .any(|g| g == "everyone" || owner.groups.contains(g))
                })
            })
            .map(|(_, id)| id)
            .chain(
                self.directs
                    .iter()
                    .filter(|(people, _)| people.contains(&team.owner))
                    .map(|(_, id)| id),
            )
            .collect();
        for conversation in mine {
            if let Some((message, _)) = last.get(conversation.as_str()) {
                account.mark_read(conversation, message).await?;
            }
        }
        for name in ["product", "leadership"] {
            if let Some(id) = team.channels.get(name) {
                account.star(id, true).await?;
            }
        }

        // Mail: what reached the Owner, by subject and age.
        let reaches_owner = |a: &Address| match a {
            Address::Person(w) => *w == team.owner,
            Address::Group(g) => g == "everyone" || owner.groups.contains(g),
            Address::Mailbox(_) => false,
        };
        let mut older = Vec::new();
        for (i, timed) in timeline.iter().enumerate() {
            let Act::Send(send) = &timed.act else {
                continue;
            };
            if send.by == team.owner
                || !send
                    .to
                    .iter()
                    .chain(&send.cc)
                    .chain(&send.bcc)
                    .any(reaches_owner)
            {
                continue;
            }
            let Some(item) = self.made(i) else {
                continue;
            };
            if timed.at <= today - Duration::days(3) {
                older.push((item.to_owned(), send.subject.to_lowercase()));
            }
        }
        let items: Vec<String> = older.iter().map(|(id, _)| id.clone()).collect();
        for chunk in items.chunks(50) {
            account.mark_mail_read(chunk, true).await?;
        }
        let folder_for = |subject: &str| -> Option<&String> {
            let name = if ["offer", "role", "candidate"]
                .iter()
                .any(|w| subject.contains(w))
            {
                "Hiring"
            } else if ["renewal", "insurance"].iter().any(|w| subject.contains(w)) {
                "Vendors"
            } else {
                return None;
            };
            team.folders.get(name)
        };
        let labels: Vec<&String> = team.labels.values().collect();
        for (item, subject) in &older {
            if let Some(folder) = folder_for(subject) {
                account
                    .file_mail(std::slice::from_ref(item), &owner.mailbox, folder)
                    .await?;
            } else if random.chance(60) {
                account
                    .file_mail(std::slice::from_ref(item), &owner.mailbox, "archive")
                    .await?;
            }
            if random.chance(12)
                && let Some(label) = random.pick(&labels)
            {
                account.label_mail(item, label, true).await?;
            }
            if random.chance(5) {
                account.star_mail(item, true).await?;
            }
        }

        // The org's Owner leaves one draft and one scheduled mail, as the script's own team's.
        if !team.naming.is_script() {
            return self.finish_issues(script).await;
        }
        // A draft to the leadership group, and a mail scheduled for next Monday.
        let leadership = team.groups.get("Leadership").cloned().into_iter().collect();
        account
            .save_mail_draft(
                None,
                &Composed {
                    from: None,
                    subject: script.owner.draft_subject.clone(),
                    body: Some(team.body(&script.owner.draft_text)?),
                    to: leadership,
                    cc: Vec::new(),
                    bcc: Vec::new(),
                    reply_to: None,
                    forwarded: None,
                    importance: None,
                    respond_by: None,
                    approval: false,
                    note: false,
                    attachments: Vec::new(),
                },
                None,
            )
            .await?;
        let mut monday = scheduled_after + Duration::days(1);
        while monday.weekday() != Weekday::Monday {
            monday += Duration::days(1);
        }
        let monday = monday.replace_time(time::Time::from_hms(14, 0, 0)?);
        let everyone = team.groups.get("everyone").cloned().into_iter().collect();
        account
            .save_mail_draft(
                None,
                &Composed {
                    from: None,
                    subject: script.owner.scheduled_subject.clone(),
                    body: Some(team.body(&script.owner.scheduled_text)?),
                    to: everyone,
                    cc: Vec::new(),
                    bcc: Vec::new(),
                    reply_to: None,
                    forwarded: None,
                    importance: None,
                    respond_by: None,
                    approval: false,
                    note: false,
                    attachments: Vec::new(),
                },
                Some(&monday.format(&Rfc3339)?),
            )
            .await?;
        self.refused.extend(settle_all(account).await?);
        self.finish_issues(script).await
    }

    /// The milestones already due, closed by the list's maker.
    async fn finish_issues(&mut self, script: &Script) -> anyhow::Result<()> {
        let team = self.team;
        if let Some(lead) = team.people.iter().find(|p| p.slot == script.issues.by) {
            for m in script.issues.milestones.iter().filter(|m| m.due_days < 0) {
                if let Some(id) = team.milestones.get(&m.name) {
                    lead.account
                        .update_milestone(id, &json!({ "closed": true }))
                        .await?;
                }
            }
        }
        for person in &team.people {
            self.refused.extend(settle_all(&person.account).await?);
        }
        Ok(())
    }
}

/// The conversation `id` became, when the server answered with one the people already had
/// (spec 8.2).
async fn moved_to(account: &Account, id: &str) -> anyhow::Result<String> {
    let LiveResult::Conversations(list) = account.read(LiveQuery::Conversations).await? else {
        return Ok(id.to_owned());
    };
    Ok(list.moved.get(id).cloned().unwrap_or_else(|| id.to_owned()))
}
