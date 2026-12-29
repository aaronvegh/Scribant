//! The day: everyone at once, each at their own pace, doing what a team does, far more often
//! than a team does it. Each change is timed from when the person makes it until the server has
//! answered it (committed), and each message from when it is sent until another member's
//! device holds it (fan-out).

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use scribant_client_core::documents::{DocumentEvent, DocumentSink};
use scribant_client_core::mail::Composed;
use scribant_client_core::view::{OutboxStatus, SearchQueryView};
use scribant_client_core::{Account, chat};
use scribant_docs::{Document, FRAGMENT};
use serde_json::{Value, json};
use tokio::time::Instant;
use yrs::{
    Text as _, Transact as _, XmlElementPrelim, XmlElementRef, XmlFragment as _, XmlTextPrelim,
    XmlTextRef,
};

use super::light;
use super::org::{CHAT, ISSUES, MAIL, Org};
use super::people::{Awaited, PATIENCE, Person};
use super::{Record, Settings};

/// What a person does next, with how often, in thousandths.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// Posts in their team's channel.
    TeamPost,
    /// Posts in #home, to everyone.
    HomePost,
    /// Posts in #random, to half the org.
    RandomPost,
    /// Writes to a teammate directly.
    Direct,
    /// Reads a conversation up to its newest message.
    Read,
    /// Sends mail to a teammate or two.
    SendMail,
    /// Reads the mail sent to them.
    ReadMail,
    FileIssue,
    MoveIssue,
    CommentIssue,
    /// Adds a paragraph to their team's document.
    EditDocument,
    Search,
    /// Quits the app and opens it again.
    Restart,
}

const MIX: [(Act, u32); 13] = [
    (Act::TeamPost, 280),
    (Act::HomePost, 40),
    (Act::RandomPost, 50),
    (Act::Direct, 150),
    (Act::Read, 140),
    (Act::SendMail, 70),
    (Act::ReadMail, 50),
    (Act::FileIssue, 30),
    (Act::MoveIssue, 30),
    (Act::CommentIssue, 30),
    (Act::EditDocument, 40),
    (Act::Search, 80),
    (Act::Restart, 10),
];

const WORDS: [&str; 32] = [
    "release",
    "deploy",
    "build",
    "review",
    "design",
    "billing",
    "latency",
    "onboarding",
    "invoice",
    "roadmap",
    "standup",
    "customer",
    "migration",
    "dashboard",
    "outage",
    "metrics",
    "sprint",
    "backlog",
    "refactor",
    "pricing",
    "support",
    "launch",
    "feedback",
    "schema",
    "rollout",
    "budget",
    "hiring",
    "contract",
    "security",
    "audit",
    "cache",
    "search",
];

/// What everyone shares while the day runs.
pub struct Day<'a> {
    pub org: &'a Org,
    pub settings: &'a Settings,
    pub record: &'a Record,
    /// The newest message in each conversation, which a reader reads up to.
    newest: Mutex<HashMap<String, String>>,
    /// Mail each person has been sent and not yet read.
    unread_mail: Vec<Mutex<Vec<String>>>,
    /// Issues filed, with their team.
    issues: Mutex<Vec<(usize, String)>>,
}

impl<'a> Day<'a> {
    pub fn new(org: &'a Org, settings: &'a Settings, record: &'a Record) -> Self {
        Self {
            org,
            settings,
            record,
            newest: Mutex::new(HashMap::new()),
            unread_mail: (0..org.people.len())
                .map(|_| Mutex::new(Vec::new()))
                .collect(),
            issues: Mutex::new(Vec::new()),
        }
    }

    /// One person's day, until `until`.
    pub async fn live(&self, person: &Person, until: Instant) {
        let mut random = Random::new(0x5EED_0000 + person.index as u64);
        // Not everyone starts at once.
        let mut next = Instant::now() + self.settings.pace.mul_f64(random.unit());
        loop {
            tokio::time::sleep_until(next.min(until)).await;
            if Instant::now() >= until {
                return;
            }
            let act = random.act();
            if let Err(error) = self.act(person, act, &mut random).await {
                self.record
                    .error(format!("{} ({act:?}): {error}", person.name));
            }
            self.record.acted();
            next = Instant::now() + self.settings.pace.mul_f64(random.exponential());
        }
    }

    async fn act(&self, person: &Person, act: Act, random: &mut Random) -> Result<(), String> {
        if let Some(device) = &person.light {
            return self.act_light(person, device, act, random).await;
        }
        if matches!(act, Act::Restart) {
            let took = person.restart().await;
            self.record.time("restart → live", took);
            return Ok(());
        }
        let (generation, account) = person.account().ok_or("the device is not running")?;
        let org = self.org;
        let team = &org.teams[person.team];
        let changed = async |label: &'static str, sent: Instant| {
            self.committed(person, generation, &account, on_core(label), sent)
                .await
        };
        match act {
            Act::TeamPost | Act::HomePost | Act::RandomPost | Act::Direct => {
                let (conversation, readers, label) = self.conversation(person, act, random);
                let sent = Instant::now();
                let message = account
                    .post_message(&conversation, text(&random.sentence()), &[], false)
                    .await
                    .map_err(|e| e.to_string())?;
                changed(label, sent).await?;
                self.posted(conversation, message, sent, readers, random);
            }
            Act::Read => {
                if let Some((conversation, message)) = self.to_read(person, random) {
                    let sent = Instant::now();
                    account
                        .mark_read(&conversation, &message)
                        .await
                        .map_err(|e| e.to_string())?;
                    changed("mark read", sent).await?;
                }
            }
            Act::SendMail => {
                let to = self.mail_to(person, random);
                let sent = Instant::now();
                let item = account
                    .send_mail(
                        None,
                        &Composed {
                            subject: random.sentence(),
                            body: Some(text(&random.sentence())),
                            to: to.iter().map(|&i| org.people[i].id.to_string()).collect(),
                            ..Composed::default()
                        },
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                changed("send mail", sent).await?;
                self.mailed(&to, &item);
            }
            Act::ReadMail => {
                let items = self.unread(person);
                if !items.is_empty() {
                    let sent = Instant::now();
                    account
                        .mark_mail_read(&items, true)
                        .await
                        .map_err(|e| e.to_string())?;
                    changed("read mail", sent).await?;
                }
            }
            Act::FileIssue => {
                let sent = Instant::now();
                let issue = account
                    .file_issue(
                        &org.issues,
                        &json!({ "title": random.sentence(), "description": text(&random.sentence()) }),
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                changed("file an issue", sent).await?;
                self.issues.lock().unwrap().push((person.team, issue));
            }
            Act::MoveIssue | Act::CommentIssue => {
                let Some(issue) = self.team_issue(person, random) else {
                    return Ok(());
                };
                let sent = Instant::now();
                if matches!(act, Act::MoveIssue) {
                    account
                        .set_issue_status(&issue, random.status())
                        .await
                        .map_err(|e| e.to_string())?;
                    changed("move an issue", sent).await?;
                } else {
                    account
                        .post_issue_comment(&issue, text(&random.sentence()), &[])
                        .await
                        .map_err(|e| e.to_string())?;
                    changed("comment on an issue", sent).await?;
                }
            }
            Act::EditDocument => {
                self.edit_document(&account, &team.document, &random.sentence())
                    .await?;
            }
            Act::Search => {
                let sent = Instant::now();
                account
                    .search(
                        SearchQueryView {
                            text: (*random.pick(&WORDS)).to_owned(),
                            ..SearchQueryView::default()
                        },
                        0,
                        20,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                self.record.time(on_core("search"), sent.elapsed());
            }
            Act::Restart => unreachable!("restarting is handled above"),
        }
        Ok(())
    }

    /// The same acts on a light device, each sent as the core sends it from its outbox, and
    /// timed until the server answers. A light device edits no documents, which the people on
    /// the core do; it posts in its team's channel instead. It does not restart, but drops its
    /// connection and makes another.
    async fn act_light(
        &self,
        person: &Person,
        device: &light::Device,
        act: Act,
        random: &mut Random,
    ) -> Result<(), String> {
        let org = self.org;
        let timed =
            async |label: &'static str, app: &'static str, name: &'static str, input: Value| {
                let sent = Instant::now();
                device.act(app, name, &input).await?;
                self.record.time(label, sent.elapsed());
                Ok::<_, String>(sent)
            };
        match act {
            Act::TeamPost | Act::HomePost | Act::RandomPost | Act::Direct | Act::EditDocument => {
                let act = if matches!(act, Act::EditDocument) {
                    Act::TeamPost
                } else {
                    act
                };
                let (conversation, readers, label) = self.conversation(person, act, random);
                let message = chat::new_id();
                let sent = timed(
                    label,
                    CHAT,
                    "message.post",
                    json!({
                        "id": message,
                        "conversation": conversation,
                        "body": text(&random.sentence()),
                        "also_in_channel": false,
                    }),
                )
                .await?;
                self.posted(conversation, message, sent, readers, random);
            }
            Act::Read => {
                if let Some((conversation, message)) = self.to_read(person, random) {
                    timed(
                        "mark read",
                        CHAT,
                        "conversation.read",
                        json!({ "conversation": conversation, "through": message }),
                    )
                    .await?;
                }
            }
            Act::SendMail => {
                let to = self.mail_to(person, random);
                let item = chat::new_id();
                timed(
                    "send mail",
                    MAIL,
                    "mail.send",
                    json!({
                        "id": item,
                        "subject": random.sentence(),
                        "to": to.iter().map(|&i| org.people[i].id.to_string()).collect::<Vec<_>>(),
                        "cc": [],
                        "bcc": [],
                        "body": text(&random.sentence()),
                    }),
                )
                .await?;
                self.mailed(&to, &item);
            }
            Act::ReadMail => {
                let items = self.unread(person);
                if !items.is_empty() {
                    let sent = Instant::now();
                    for item in &items {
                        device
                            .act(MAIL, "mail.read", &json!({ "item": item }))
                            .await?;
                    }
                    self.record.time("read mail", sent.elapsed());
                }
            }
            Act::FileIssue => {
                let issue = chat::new_id();
                timed(
                    "file an issue",
                    ISSUES,
                    "issue.file",
                    json!({
                        "id": issue,
                        "list": org.issues,
                        "title": random.sentence(),
                        "description": text(&random.sentence()),
                    }),
                )
                .await?;
                self.issues.lock().unwrap().push((person.team, issue));
            }
            Act::MoveIssue => {
                if let Some(issue) = self.team_issue(person, random) {
                    timed(
                        "move an issue",
                        ISSUES,
                        "issue.status",
                        json!({ "issue": issue, "status": random.status() }),
                    )
                    .await?;
                }
            }
            Act::CommentIssue => {
                if let Some(issue) = self.team_issue(person, random) {
                    timed(
                        "comment on an issue",
                        ISSUES,
                        "comment.post",
                        json!({ "id": chat::new_id(), "issue": issue, "body": text(&random.sentence()) }),
                    )
                    .await?;
                }
            }
            Act::Search => {
                let sent = Instant::now();
                device.search((*random.pick(&WORDS)).to_owned()).await?;
                self.record.time("search", sent.elapsed());
            }
            Act::Restart => {
                let took = person.reconnect(device).await?;
                self.record.time("reconnect → caught up", took);
            }
        }
        Ok(())
    }

    /// Where a post goes, who may read it, and its label.
    fn conversation(
        &self,
        person: &Person,
        act: Act,
        random: &mut Random,
    ) -> (String, Vec<usize>, &'static str) {
        let org = self.org;
        let others = |keep: &dyn Fn(usize) -> bool| -> Vec<usize> {
            (0..org.people.len())
                .filter(|&i| i != person.index && keep(i))
                .collect()
        };
        match act {
            Act::HomePost => (org.home.clone(), others(&|_| true), "post in #home"),
            Act::RandomPost if Org::in_random(person.index) => (
                org.random.clone(),
                others(&Org::in_random),
                "post in #random",
            ),
            Act::Direct if !org.directs[person.index].is_empty() => {
                let (with, id) = random.pick(&org.directs[person.index]);
                (id.clone(), vec![*with], "direct message")
            }
            _ => (
                org.teams[person.team].channel.clone(),
                others(&|i| org.people[i].team == person.team),
                "post in team",
            ),
        }
    }

    /// Notes a message the server has taken: the newest in its conversation, which another
    /// member, whose device is up, waits to see.
    fn posted(
        &self,
        conversation: String,
        message: String,
        sent: Instant,
        readers: Vec<usize>,
        random: &mut Random,
    ) {
        self.newest
            .lock()
            .unwrap()
            .insert(conversation, message.clone());
        let steady: Vec<usize> = readers
            .into_iter()
            .filter(|&i| self.org.people[i].steady.load(Ordering::SeqCst))
            .collect();
        if !steady.is_empty() {
            let reader = &self.org.people[*random.pick(&steady)];
            reader
                .awaited
                .lock()
                .unwrap()
                .push(Awaited { message, sent });
            reader.objects.notify_one();
        }
    }

    /// One of the person's conversations with a message in it, and its newest message.
    fn to_read(&self, person: &Person, random: &mut Random) -> Option<(String, String)> {
        let org = self.org;
        let mut mine = vec![org.home.clone(), org.teams[person.team].channel.clone()];
        if Org::in_random(person.index) {
            mine.push(org.random.clone());
        }
        mine.extend(org.directs[person.index].iter().map(|(_, id)| id.clone()));
        let conversation = random.pick(&mine).clone();
        let newest = self.newest.lock().unwrap().get(&conversation).cloned();
        newest.map(|message| (conversation, message))
    }

    /// A teammate or two to send mail to.
    fn mail_to(&self, person: &Person, random: &mut Random) -> Vec<usize> {
        let teammates: Vec<usize> = self.org.teams[person.team]
            .members
            .iter()
            .copied()
            .filter(|&i| i != person.index)
            .collect();
        let mut to = vec![*random.pick(&teammates)];
        if random.below(2) == 0 {
            to.push(*random.pick(&teammates));
        }
        to.dedup();
        to
    }

    fn mailed(&self, to: &[usize], item: &str) {
        for &i in to {
            self.unread_mail[i].lock().unwrap().push(item.to_owned());
        }
    }

    /// The mail the person has been sent and not read, which they now read.
    fn unread(&self, person: &Person) -> Vec<String> {
        std::mem::take(&mut *self.unread_mail[person.index].lock().unwrap())
    }

    /// An issue the person's team filed, if any.
    fn team_issue(&self, person: &Person, random: &mut Random) -> Option<String> {
        let ours: Vec<String> = self
            .issues
            .lock()
            .unwrap()
            .iter()
            .filter(|(t, _)| *t == person.team)
            .map(|(_, id)| id.clone())
            .collect();
        (!ours.is_empty()).then(|| random.pick(&ours).clone())
    }

    /// Waits until the server has answered every change on the device, and records how long
    /// that took from `sent` under `label`. A refusal is an error.
    async fn committed(
        &self,
        person: &Person,
        generation: u64,
        account: &Account,
        label: &'static str,
        sent: Instant,
    ) -> Result<(), String> {
        let deadline = sent + PATIENCE;
        loop {
            let entries = account.outbox().await.map_err(|e| e.to_string())?;
            let mut refused = Vec::new();
            for entry in entries.iter().filter(|e| e.status == OutboxStatus::Refused) {
                refused.push(format!("{} refused: {:?}", entry.operation, entry.refusal));
                let _ = account.discard(&entry.id).await;
            }
            for undone in account.take_undone(None).await.map_err(|e| e.to_string())? {
                refused.push(format!("{} undone: {:?}", undone.operation, undone.refusal));
            }
            if !refused.is_empty() {
                return Err(refused.join("; "));
            }
            if !entries.iter().any(|e| e.status == OutboxStatus::Pending) {
                self.record.time(label, sent.elapsed());
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(format!("not answered within {PATIENCE:?}"));
            }
            if person.generation.load(Ordering::SeqCst) != generation {
                return Err("the device restarted while a change was pending".into());
            }
            let _ = tokio::time::timeout(Duration::from_millis(50), person.outbox.notified()).await;
        }
    }

    /// Opens the document, adds a paragraph, waits until the server holds it, and closes it, as
    /// the editor does. The edit is timed from when it is made until it is stored.
    async fn edit_document(
        &self,
        account: &Account,
        document: &str,
        words: &str,
    ) -> Result<(), String> {
        let mirror = Arc::new(Mutex::new(Document::new()));
        let editable = Arc::new(Mutex::new(None));
        let sink: DocumentSink = {
            let (mirror, editable) = (Arc::clone(&mirror), Arc::clone(&editable));
            Arc::new(move |event| match &event {
                DocumentEvent::Updated(update) => {
                    let _ = mirror
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .apply(update);
                }
                DocumentEvent::Access(given) => {
                    *editable.lock().unwrap_or_else(PoisonError::into_inner) = Some(*given);
                }
                DocumentEvent::Ended => {}
            })
        };
        let opened_at = Instant::now();
        let opened = account
            .open_document(document, sink)
            .await
            .map_err(|e| e.to_string())?;
        if opened.access.is_some() {
            *editable.lock().unwrap() = opened.access;
        }
        mirror
            .lock()
            .unwrap()
            .apply(&opened.state)
            .map_err(|e| e.to_string())?;
        let result = async {
            while editable.lock().unwrap().is_none() {
                if opened_at.elapsed() > PATIENCE {
                    return Err("the document's session never started".to_owned());
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            self.record.time("open a document", opened_at.elapsed());
            let update = {
                let mirror = mirror.lock().unwrap();
                let doc = mirror.doc().map_err(|e| e.to_string())?;
                let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
                let mut txn = doc.transact_mut();
                let at = fragment.len(&txn);
                let paragraph: XmlElementRef =
                    fragment.insert(&mut txn, at, XmlElementPrelim::empty("paragraph"));
                let text: XmlTextRef = paragraph.insert(&mut txn, 0, XmlTextPrelim::new(""));
                text.insert(&mut txn, 0, words);
                txn.encode_update_v1()
            };
            let sent = Instant::now();
            account
                .edit_document(document, opened.viewer, update)
                .await
                .map_err(|e| e.to_string())?;
            while account
                .document_unsent(document)
                .await
                .map_err(|e| e.to_string())?
            {
                if sent.elapsed() > PATIENCE {
                    return Err("a document's edit was never stored".to_owned());
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            self.record.time("edit a document", sent.elapsed());
            Ok(())
        }
        .await;
        account
            .close_document(document, opened.viewer)
            .await
            .map_err(|e| e.to_string())?;
        result
    }

    /// Watches for the messages `person` waits to see, until `done` is set and none are left.
    /// Each is timed from when it was sent until the device holds it.
    pub async fn watch(&self, person: &Person, done: &tokio::sync::watch::Receiver<bool>) {
        let mut pruned = Instant::now();
        loop {
            let _ =
                tokio::time::timeout(Duration::from_millis(100), person.objects.notified()).await;
            let waiting: Vec<String> = person
                .awaited
                .lock()
                .unwrap()
                .iter()
                .map(|a| a.message.clone())
                .collect();
            if let Some(device) = &person.light
                && pruned.elapsed() > PATIENCE
            {
                // Nobody waits for what came before the oldest change still pending could.
                device.forget_seen(Instant::now() - PATIENCE * 2);
                pruned = Instant::now();
            }
            if waiting.is_empty() {
                if *done.borrow() {
                    return;
                }
                continue;
            }
            if let Some(device) = &person.light {
                for message in waiting {
                    let arrived = device.seen(&message);
                    self.arrived(person, &message, arrived, "fan-out");
                }
                continue;
            }
            let Some((generation, account)) = person.account() else {
                continue;
            };
            for message in waiting {
                let held = match account.object(&message).await {
                    Ok(held) => held.is_some().then(Instant::now),
                    // The device restarted under the check; what it waited for is let go.
                    Err(_)
                        if person.generation.load(Ordering::SeqCst) != generation
                            || !person.steady.load(Ordering::SeqCst) =>
                    {
                        break;
                    }
                    Err(error) => {
                        self.record
                            .error(format!("{} reading a message: {error}", person.name));
                        None
                    }
                };
                self.arrived(person, &message, held, on_core("fan-out"));
            }
        }
    }

    /// Notes that `message`, which `person` waits for, reached their device `at`; or, if it has
    /// not and never will in time, that it never did.
    fn arrived(&self, person: &Person, message: &str, at: Option<Instant>, label: &'static str) {
        let mut awaited = person.awaited.lock().unwrap();
        let Some(index) = awaited.iter().position(|a| a.message == message) else {
            return;
        };
        if let Some(at) = at {
            let a = awaited.remove(index);
            self.record
                .time(label, at.saturating_duration_since(a.sent));
        } else if awaited[index].sent.elapsed() > PATIENCE {
            awaited.remove(index);
            self.record
                .error(format!("a message never reached {}'s device", person.name));
        }
    }
}

/// What a person on the client core does is labelled apart: its times include the core's own
/// work, as the app's user sees them, where a light device's are the server's alone.
pub fn on_core(label: &'static str) -> &'static str {
    match label {
        "post in team" => "post in team (core)",
        "post in #home" => "post in #home (core)",
        "post in #random" => "post in #random (core)",
        "direct message" => "direct message (core)",
        "mark read" => "mark read (core)",
        "send mail" => "send mail (core)",
        "read mail" => "read mail (core)",
        "file an issue" => "file an issue (core)",
        "move an issue" => "move an issue (core)",
        "comment on an issue" => "comment on an issue (core)",
        "search" => "search (core)",
        "fan-out" => "fan-out to a core",
        other => other,
    }
}

/// A message's body: words, as the editor writes them.
fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

/// A small, seeded source of choices (`SplitMix64`), so each run makes the same ones.
struct Random(u64);

impl Random {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }

    /// A number in (0, 1].
    #[allow(clippy::cast_precision_loss, reason = "53 bits are plenty")]
    fn unit(&mut self) -> f64 {
        ((self.next() >> 11) + 1) as f64 / (1u64 << 53) as f64
    }

    /// The wait until a person's next act: exponential, with a mean of one.
    fn exponential(&mut self) -> f64 {
        -self.unit().ln()
    }

    fn pick<'t, T>(&mut self, from: &'t [T]) -> &'t T {
        &from[self.below(from.len())]
    }

    fn act(&mut self) -> Act {
        let total: u32 = MIX.iter().map(|(_, w)| w).sum();
        let mut at = u32::try_from(self.below(total as usize)).unwrap_or(0);
        for (act, weight) in MIX {
            if at < weight {
                return act;
            }
            at -= weight;
        }
        Act::TeamPost
    }

    fn status(&mut self) -> &'static str {
        self.pick(&["open", "progress", "fixed"])
    }

    fn sentence(&mut self) -> String {
        let n = 5 + self.below(8);
        (0..n)
            .map(|_| *self.pick(&WORDS))
            .collect::<Vec<_>>()
            .join(" ")
    }
}
