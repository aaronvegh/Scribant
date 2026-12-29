//! Support from outside (decisions 0098 to 0106): customers write to a support mailbox, which
//! makes each conversation a ticket; its people claim it, write internal notes, answer the
//! customer, set its status and priority, and link the issue it reports. Some mail from outside
//! is held as spam, and one customer's address no longer exists, so the answer to them bounces.
//!
//! **A support scene** starts with customer C writing to the mailbox `to`. M is one of the
//! mailbox's people, who takes the ticket. Its `then` steps:
//! - `M claim` takes it;
//! - `M note: text` writes an internal note, and `M reply: text` answers the customer;
//! - `C: text` is the customer writing again, answering the last reply;
//! - `M status open`, `waiting` or `solved`, and `M priority low`, `normal`, `high` or
//!   `urgent`;
//! - `M link` links the issue the scene's `bug` files: the first filed before the ticket;
//! - `fixed` waits for that issue to be fixed: the steps after it follow the fix.
//!
//! In a step, `{C}` is the customer's first name, `{company}` their company, and `{M}` the
//! first name of who answers.

use std::collections::BTreeMap;

use anyhow::{Context as _, bail};
use serde::Deserialize;
use time::{Duration, OffsetDateTime};

use super::{Act, ActRef, Laying, MailboxDecl, Random, Who, one, re};

/// The org's mail from outside.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct OutsideDecl {
    /// The org's mail domain: each role mailbox has an address there.
    pub(in super::super) domain: String,
    /// The role mailboxes with support on, by address, and their tickets' keys.
    pub(in super::super) support: BTreeMap<String, String>,
}

/// Someone outside who writes in.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct CustomerDecl {
    pub(in super::super) name: String,
    pub(in super::super) address: String,
    pub(in super::super) company: String,
    /// Their address no longer exists: mail to it bounces. They are cast only by name.
    #[serde(default)]
    pub(in super::super) gone: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct SupportScene {
    /// The mailbox written to, by address.
    #[serde(default = "support")]
    pub(in super::super) to: String,
    /// A customer's name; one of those not gone, at random, when not given.
    #[serde(default)]
    pub(in super::super) customer: Option<String>,
    pub(in super::super) subject: String,
    pub(in super::super) text: String,
    /// The title of the bug scene whose issue the ticket reports.
    #[serde(default)]
    pub(in super::super) bug: Option<String>,
    #[serde(default)]
    pub(in super::super) then: Vec<String>,
    #[serde(default = "one")]
    pub(in super::super) weight: u32,
}

fn support() -> String {
    "support".into()
}

/// Mail from outside that is spam: held for the mailbox's people to decide.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct HeldDecl {
    pub(in super::super) name: String,
    /// From a domain whose SPF record names another sender.
    pub(in super::super) address: String,
    #[serde(default = "support")]
    pub(in super::super) to: String,
    pub(in super::super) subject: String,
    pub(in super::super) text: String,
    /// One of the mailbox's people lets it through.
    #[serde(default)]
    pub(in super::super) release: bool,
}

/// Mail a customer sends in.
#[derive(Debug, Clone)]
pub(in super::super) struct WriteIn {
    /// One of the mailbox's people, whose device finds it when it arrives.
    pub(in super::super) by: Who,
    pub(in super::super) name: String,
    pub(in super::super) address: String,
    /// The mailbox, by address.
    pub(in super::super) to: String,
    pub(in super::super) subject: String,
    pub(in super::super) text: String,
    /// The ticket it adds to: its first item.
    pub(in super::super) conversation: Option<ActRef>,
    /// The org's mail it answers.
    pub(in super::super) answers: Option<ActRef>,
    /// Spam, held in the Quarantine.
    pub(in super::super) held: bool,
}

/// An issue filed by a bug scene, and when it was fixed, if it was.
#[derive(Debug, Clone)]
pub(super) struct Filed {
    pub(super) title: String,
    pub(super) issue: ActRef,
    pub(super) at: OffsetDateTime,
    pub(super) fixed: Option<OffsetDateTime>,
}

/// What a support step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SupportStep<'a> {
    Claim,
    Note(&'a str),
    Reply(&'a str),
    Customer(&'a str),
    Status(&'a str),
    Priority(&'a str),
    Link,
    Fixed,
}

fn support_step(step: &str) -> anyhow::Result<SupportStep<'_>> {
    if step.trim() == "fixed" {
        return Ok(SupportStep::Fixed);
    }
    if let Some(text) = step.strip_prefix("C:") {
        return Ok(SupportStep::Customer(text.trim()));
    }
    let Some(rest) = step.strip_prefix("M ") else {
        bail!("a support step is `fixed`, `C: text`, or starts with M: {step:?}");
    };
    if let Some(text) = rest.strip_prefix("note:") {
        return Ok(SupportStep::Note(text.trim()));
    }
    if let Some(text) = rest.strip_prefix("reply:") {
        return Ok(SupportStep::Reply(text.trim()));
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    match words.as_slice() {
        ["claim"] => Ok(SupportStep::Claim),
        ["link"] => Ok(SupportStep::Link),
        ["status", s @ ("open" | "waiting" | "solved")] => Ok(SupportStep::Status(s)),
        ["priority", p @ ("low" | "normal" | "high" | "urgent")] => Ok(SupportStep::Priority(p)),
        _ => bail!(
            "a support step is M claim, link, note:, reply:, status open|waiting|solved or priority low|normal|high|urgent: {step:?}"
        ),
    }
}

/// Checks the script's support scenes, customers and held mail.
pub(super) fn check(script: &super::Script) -> anyhow::Result<()> {
    let has_mailbox = |address: &str| script.mailboxes.iter().any(|m| m.address == address);
    if let Some(outside) = &script.outside {
        for address in outside.support.keys() {
            if !has_mailbox(address) {
                bail!("support is on for an unknown mailbox {address:?}");
            }
        }
    } else if !script.support.is_empty() || !script.held.is_empty() {
        bail!("support scenes and held mail need [outside]");
    }
    let supported = |address: &str| {
        script
            .outside
            .as_ref()
            .is_some_and(|o| o.support.contains_key(address))
    };
    for scene in &script.support {
        if !supported(&scene.to) {
            bail!(
                "a support scene writes to {:?}, which has no support on",
                scene.to
            );
        }
        if let Some(name) = &scene.customer
            && !script.customers.iter().any(|c| &c.name == name)
        {
            bail!("a support scene names an unknown customer {name:?}");
        }
        if let Some(bug) = &scene.bug
            && !script.bugs.iter().any(|b| &b.title == bug)
        {
            bail!("a support scene names an unknown bug {bug:?}");
        }
        for step in &scene.then {
            let step = support_step(step)?;
            if matches!(step, SupportStep::Link | SupportStep::Fixed) && scene.bug.is_none() {
                bail!(
                    "a support scene links or waits for a fix with no bug: {:?}",
                    scene.subject
                );
            }
        }
    }
    for held in &script.held {
        if !has_mailbox(&held.to) {
            bail!("held mail is to an unknown mailbox {:?}", held.to);
        }
    }
    if script.customers.iter().all(|c| c.gone) && !script.support.is_empty() {
        bail!("support scenes need a customer whose address works");
    }
    Ok(())
}

impl Laying<'_> {
    fn mailbox(&self, address: &str) -> Option<&MailboxDecl> {
        self.script.mailboxes.iter().find(|m| m.address == address)
    }

    /// One of the people of the mailbox at `address`.
    fn mailbox_member(&self, address: &str, random: &mut Random) -> Option<Who> {
        let group = self.mailbox(address)?.group.clone();
        random.pick(&self.in_groups(&[group])).copied()
    }

    /// `text` with the customer's and the answerer's names, and the script's words.
    fn fill_support(
        &self,
        text: &str,
        customer: &CustomerDecl,
        member: Who,
        random: &mut Random,
    ) -> String {
        let cast = BTreeMap::from([('M', member)]);
        let first = customer.name.split_whitespace().next().unwrap_or_default();
        let text = text
            .replace("{C}", first)
            .replace("{company}", &customer.company);
        self.fill(&text, &cast, random)
    }

    /// A customer's ticket, from their first mail through the steps after it.
    #[allow(
        clippy::too_many_lines,
        reason = "one ticket, step by step: the customer, the mailbox's person, and the issue"
    )]
    pub(super) fn support(
        &mut self,
        scene: &SupportScene,
        start: OffsetDateTime,
        random: &mut Random,
    ) {
        let script = self.script;
        let customer = if let Some(name) = &scene.customer {
            script.customers.iter().find(|c| &c.name == name)
        } else {
            let working: Vec<&CustomerDecl> = script.customers.iter().filter(|c| !c.gone).collect();
            random.pick(&working).copied()
        };
        let Some(customer) = customer else {
            return;
        };
        let Some(member) = self.mailbox_member(&scene.to, random) else {
            return;
        };
        // The issue it reports: the first filed before the customer writes. A customer who
        // would write before it is filed writes a day or so after, about the same bug.
        let filed = scene.bug.as_ref().and_then(|title| {
            let mine = self.filed.iter().filter(|f| &f.title == title);
            mine.clone()
                .find(|f| f.at < start)
                .or_else(|| mine.min_by_key(|f| f.at))
                .cloned()
        });
        let start = match &filed {
            Some(f) if f.at >= start => f.at + Duration::hours(random.between(20, 72)),
            _ => start,
        };
        let subject = self.fill_support(&scene.subject, customer, member, random);
        let text = self.fill_support(&scene.text, customer, member, random);
        let Some(first) = self.push(
            start,
            Act::WriteIn(Box::new(WriteIn {
                by: member,
                name: customer.name.clone(),
                address: customer.address.clone(),
                to: scene.to.clone(),
                subject: subject.clone(),
                text,
                conversation: None,
                answers: None,
                held: false,
            })),
        ) else {
            return;
        };
        let mailbox = scene.to.clone();
        let mut latest_in = first;
        let mut latest_out: Option<ActRef> = None;
        let mut at = start;
        for step in &scene.then {
            let Ok(step) = support_step(step) else {
                continue;
            };
            at += match step {
                // A customer answers within the day, or the next.
                SupportStep::Customer(_) => Duration::minutes(random.between(40, 1500)),
                SupportStep::Fixed => Duration::ZERO,
                _ => Duration::minutes(random.between(10, 240)),
            };
            let act = match step {
                SupportStep::Fixed => {
                    let Some(fix_at) = filed.as_ref().and_then(|f| f.fixed) else {
                        return;
                    };
                    at = at.max(fix_at + Duration::minutes(random.between(30, 300)));
                    continue;
                }
                SupportStep::Claim => Act::Claim {
                    by: member,
                    item: first,
                    mailbox: mailbox.clone(),
                },
                SupportStep::Note(words) | SupportStep::Reply(words) => Act::Answer {
                    by: member,
                    item: latest_in,
                    mailbox: mailbox.clone(),
                    text: self.fill_support(words, customer, member, random),
                    note: matches!(step, SupportStep::Note(_)),
                },
                SupportStep::Customer(words) => Act::WriteIn(Box::new(WriteIn {
                    by: member,
                    name: customer.name.clone(),
                    address: customer.address.clone(),
                    to: mailbox.clone(),
                    subject: re(&subject),
                    text: self.fill_support(words, customer, member, random),
                    conversation: Some(first),
                    answers: latest_out,
                    held: false,
                })),
                SupportStep::Status(status) => Act::SetTicket {
                    by: member,
                    item: first,
                    mailbox: mailbox.clone(),
                    status: Some(status.to_owned()),
                    priority: None,
                },
                SupportStep::Priority(priority) => Act::SetTicket {
                    by: member,
                    item: first,
                    mailbox: mailbox.clone(),
                    status: None,
                    priority: Some(priority.to_owned()),
                },
                SupportStep::Link => {
                    let Some(filed) = &filed else {
                        continue;
                    };
                    Act::LinkTicket {
                        by: member,
                        item: first,
                        mailbox: mailbox.clone(),
                        issue: filed.issue,
                    }
                }
            };
            let Some(made) = self.push(at, act) else {
                return;
            };
            match step {
                SupportStep::Customer(_) => latest_in = made,
                SupportStep::Reply(_) => latest_out = Some(made),
                _ => {}
            }
        }
    }

    /// Spam, held; and let through a little later if the script says so.
    pub(super) fn held(&mut self, held: &HeldDecl, start: OffsetDateTime, random: &mut Random) {
        let Some(member) = self.mailbox_member(&held.to, random) else {
            return;
        };
        let Some(item) = self.push(
            start,
            Act::WriteIn(Box::new(WriteIn {
                by: member,
                name: held.name.clone(),
                address: held.address.clone(),
                to: held.to.clone(),
                subject: held.subject.clone(),
                text: held.text.clone(),
                conversation: None,
                answers: None,
                held: true,
            })),
        ) else {
            return;
        };
        if held.release {
            self.push(
                start + Duration::minutes(random.between(30, 600)),
                Act::Release { by: member, item },
            );
        }
    }
}

/// The domain of an address.
pub(in super::super) fn domain_of(address: &str) -> anyhow::Result<&str> {
    address
        .rsplit_once('@')
        .map(|(_, d)| d)
        .with_context(|| format!("{address:?} is not an address"))
}
