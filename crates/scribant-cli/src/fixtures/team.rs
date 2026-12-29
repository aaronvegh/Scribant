//! The fixture's org and its teams: each person a real client on an enrolled device of their
//! own, and the org set up as its people would set it up (decision 0071). The team and small
//! scales have one team, the script's own; the large org has many, each built from the script
//! under names of its own, with the Owner and Claude in all of them (decision 0167).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::Context as _;
use scribant_client_core::admin::AddressFor;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::{MailAway, MailRule, MailTagKind};
use scribant_client_core::markdown::{self, Mentionable};
use scribant_client_core::secrets::SecretStore;
use scribant_client_core::secrets::file::FileSecrets;
use scribant_client_core::view::{ConnectionView, OutboxStatus};
use scribant_client_core::{Account, Client, ClientConfig, EnrolRequest, KeyVault, SoftwareVault};
use scribant_model::PrincipalId;
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::plan::{Member, Script, domain_of};
use super::progress::{SavedOrg, SavedPerson, SavedTeam};
use super::{World, eventually, eventually_within};

/// How long a device opened again may take to catch up with the server. A device whose cursor
/// is behind a change of access anywhere in the org is sent everything it can see again (spec
/// 5.6), and the Owner's and Claude's devices see all 16 teams' history: about 50,000 objects
/// half a year into the large org.
const CATCHING_UP: std::time::Duration = std::time::Duration::from_mins(30);

pub(super) const CHAT: &str = "coldline.chat";
pub(super) const MAIL: &str = "coldline.mail";

/// One person, on their own device.
#[derive(Clone)]
pub(super) struct Person {
    pub(super) name: String,
    /// Their place in the script: the script's name for it (see [`Member::slot`]).
    pub(super) slot: String,
    pub(super) groups: Vec<String>,
    /// Their principal id.
    pub(super) id: String,
    pub(super) account: Account,
    /// Their own mailbox's id.
    pub(super) mailbox: String,
    /// Their device's folder, under the fixture's `devices`.
    pub(super) device: String,
}

impl Person {
    fn saved(&self) -> SavedPerson {
        SavedPerson {
            name: self.name.clone(),
            slot: self.slot.clone(),
            groups: self.groups.clone(),
            id: self.id.clone(),
            mailbox: self.mailbox.clone(),
            device: self.device.clone(),
        }
    }

    /// The person as saved, on their device, opened again.
    async fn resume(world: &World, saved: &SavedPerson) -> anyhow::Result<(Client, Self)> {
        let (client, account) = reopen(world, &saved.device).await?;
        Ok((
            client,
            Self {
                name: saved.name.clone(),
                slot: saved.slot.clone(),
                groups: saved.groups.clone(),
                id: saved.id.clone(),
                account,
                mailbox: saved.mailbox.clone(),
                device: saved.device.clone(),
            },
        ))
    }
}

/// A role mailbox.
pub(super) struct RoleMailbox {
    pub(super) id: String,
    pub(super) audience: String,
}

/// How one team's names differ from the script's. The script's own team keeps them all; each
/// other team has its product, its people's names, and names that say whose they are: "Engineering
/// · Beacon", `support-beacon@`, `BEA-1` (decision 0167).
pub(super) struct Naming {
    /// The script's product, which the team's texts name and this team's replaces.
    script_product: String,
    /// The script's people's names, which the team's texts name and this team's replace.
    script_people: Vec<String>,
    /// The team's product: its space's name.
    pub(super) product: String,
    /// The people's names, in the script's order.
    pub(super) people: Vec<String>,
    /// Whether this is another team than the script's own.
    other: bool,
}

impl Naming {
    /// The script's own team.
    pub(super) fn script(script: &Script) -> Self {
        Self {
            script_product: script.space.name.clone(),
            script_people: script.people.iter().map(|p| p.name.clone()).collect(),
            product: script.space.name.clone(),
            people: script.people.iter().map(|p| p.name.clone()).collect(),
            other: false,
        }
    }

    /// Another team, building `product`, of `people`.
    pub(super) fn other(script: &Script, product: &str, people: Vec<String>) -> Self {
        Self {
            script_product: script.space.name.clone(),
            script_people: script.people.iter().map(|p| p.name.clone()).collect(),
            product: product.to_owned(),
            people,
            other: true,
        }
    }

    /// Another team as saved: its product and people's names, and whether it is another
    /// team than the script's own.
    pub(super) fn restore(
        script: &Script,
        product: &str,
        people: Vec<String>,
        other: bool,
    ) -> Self {
        if other {
            Self::other(script, product, people)
        } else {
            Self::script(script)
        }
    }

    fn slug(&self) -> String {
        self.product.to_lowercase().replace(' ', "-")
    }

    /// The first three letters of the product, for its keys.
    fn prefix(&self) -> String {
        self.product
            .chars()
            .filter(char::is_ascii_alphabetic)
            .take(3)
            .collect::<String>()
            .to_uppercase()
    }

    /// The team's name for the script's group `name`.
    pub(super) fn group(&self, name: &str) -> String {
        if self.other {
            format!("{name} · {}", self.product)
        } else {
            name.to_owned()
        }
    }

    /// The team's name for the script's role mailbox address `address`, before the `@`.
    pub(super) fn address(&self, address: &str) -> String {
        if self.other {
            format!("{address}-{}", self.slug())
        } else {
            address.to_owned()
        }
    }

    /// The team's issue list key for the script's `key`.
    fn issue_key(&self, key: &str) -> String {
        if self.other {
            self.prefix()
        } else {
            key.to_owned()
        }
    }

    /// The team's ticket key for the script's `key`.
    fn ticket_key(&self, key: &str) -> String {
        if self.other {
            format!("{}{key}", self.prefix())
        } else {
            key.to_owned()
        }
    }

    /// A customer's address: each team's customers are its own, at domains of their own.
    pub(super) fn customer(&self, address: &str) -> String {
        match address.rsplit_once('@') {
            Some((local, domain)) if self.other => {
                let (name, tld) = domain.rsplit_once('.').unwrap_or((domain, "example"));
                format!("{local}@{name}-{}.{tld}", self.slug())
            }
            _ => address.to_owned(),
        }
    }

    /// The script's `text`, about this team's product and naming its people.
    pub(super) fn text(&self, text: &str) -> String {
        if !self.other {
            return text.to_owned();
        }
        let mut text = text.replace(&self.script_product, &self.product);
        for (from, to) in self.script_people.iter().zip(&self.people) {
            text = text.replace(from.as_str(), to);
        }
        text
    }

    /// Whether this is the script's own team, which has what the org has once: the Owner's
    /// mail rule, draft and scheduled mail.
    pub(super) const fn is_script(&self) -> bool {
        !self.other
    }
}

/// What the org has once, whatever its teams: the Owner and Claude, each on a device of their
/// own; the Owner's Mail; and the mail domain.
pub(super) struct Org {
    pub(super) owner: Person,
    pub(super) claude: Person,
    clients: Vec<Client>,
    /// The Owner's folders and labels, by name.
    pub(super) folders: BTreeMap<String, String>,
    pub(super) labels: BTreeMap<String, String>,
    /// The org's mail domain, where role mailboxes have outside addresses.
    pub(super) mail_domain: String,
    /// The org's All Members group.
    pub(super) everyone: String,
    /// The mail domain's DNS records, as (name, type, value), which the fixture's DNS serves.
    records: Vec<(String, String, String)>,
}

impl Org {
    /// Enrols the Owner with `owner_code` and Claude, and sets up what the org has once.
    pub(super) async fn build(
        world: &World,
        script: &Script,
        owner_code: &str,
        owner_name: &str,
        claude_name: &str,
        start: OffsetDateTime,
        today: OffsetDateTime,
    ) -> anyhow::Result<Self> {
        let (owner_client, account) = enrol(world, owner_code, "owner").await?;
        let owner_id = account.view().await?.user;
        let mut owner = Person {
            name: owner_name.to_owned(),
            slot: owner_name.to_owned(),
            groups: script.owner.groups.clone(),
            id: owner_id,
            account,
            mailbox: String::new(),
            device: "owner".into(),
        };
        let invited = owner.account.invite(claude_name).await?;
        let (claude_client, account) = enrol(world, &invited.code, "claude").await?;
        let mut claude = Person {
            name: claude_name.to_owned(),
            slot: claude_name.to_owned(),
            groups: script.claude.groups.clone(),
            id: invited.user,
            account,
            mailbox: String::new(),
            device: "claude".into(),
        };
        let boss = &owner.account;
        let everyone = eventually("the All Members group", || async {
            Ok(boss
                .directory()
                .await?
                .and_then(|d| d.groups.iter().find(|g| g.everyone).map(|g| g.id.clone())))
        })
        .await?;
        for (person, title) in [
            (&mut owner, &script.owner.title),
            (&mut claude, &script.claude.title),
        ] {
            own_mailbox(person, title).await?;
        }
        let (mail_domain, records) = mail_domain(world, &owner.account, script).await?;

        // The Owner's Mail: folders, labels, templates, and a week away.
        let boss = &owner.account;
        let mut folders = BTreeMap::new();
        for name in &script.owner.folders {
            folders.insert(
                name.clone(),
                boss.save_mail_tag(MailTagKind::Folder, None, name).await?,
            );
        }
        let mut labels = BTreeMap::new();
        for name in &script.owner.labels {
            labels.insert(
                name.clone(),
                boss.save_mail_tag(MailTagKind::Label, None, name).await?,
            );
        }
        for t in &script.owner.templates {
            let body = markdown::to_rich_text(&t.text, &[])?;
            boss.save_mail_template(None, &t.name, Some(&t.subject), Some(body))
                .await?;
        }
        // Away for a week, about six weeks before today.
        let away_from = (today - time::Duration::days(45)).max(start + time::Duration::days(1));
        let rfc = |t: OffsetDateTime| t.format(&time::format_description::well_known::Rfc3339);
        boss.set_mail_away(Some(&MailAway {
            starts: rfc(away_from)?,
            ends: rfc(away_from + time::Duration::days(7))?,
            subject: script.owner.away_subject.clone(),
            body: Some(markdown::to_rich_text(&script.owner.away_text, &[])?),
        }))
        .await?;
        for person in [&owner, &claude] {
            settle_one_all(&person.account).await?;
        }
        Ok(Self {
            owner,
            claude,
            clients: vec![owner_client, claude_client],
            folders,
            labels,
            mail_domain,
            everyone,
            records,
        })
    }

    pub(super) fn saved(&self) -> SavedOrg {
        SavedOrg {
            owner: self.owner.saved(),
            claude: self.claude.saved(),
            folders: self.folders.clone(),
            labels: self.labels.clone(),
            mail_domain: self.mail_domain.clone(),
            everyone: self.everyone.clone(),
            records: self.records.clone(),
        }
    }

    /// The org as saved: the Owner's and Claude's devices opened again, and the mail domain's
    /// records served again by the fixture's DNS.
    pub(super) async fn resume(world: &World, saved: &SavedOrg) -> anyhow::Result<Self> {
        for (name, kind, value) in &saved.records {
            publish(world, name, kind, value)?;
        }
        let ((owner_client, owner), (claude_client, claude)) = tokio::try_join!(
            Person::resume(world, &saved.owner),
            Person::resume(world, &saved.claude),
        )?;
        Ok(Self {
            owner,
            claude,
            clients: vec![owner_client, claude_client],
            folders: saved.folders.clone(),
            labels: saved.labels.clone(),
            mail_domain: saved.mail_domain.clone(),
            everyone: saved.everyone.clone(),
            records: saved.records.clone(),
        })
    }

    /// Issues the codes the Owner and Claude enrol their real devices with, and revokes their
    /// devices in the fixture: Claude's, then the Owner's own, last.
    pub(super) async fn hand_over(&self) -> anyhow::Result<(String, String)> {
        let boss = &self.owner.account;
        let owner_code = boss.issue_code(&self.owner.id).await?.code;
        let claude_code = boss.issue_code(&self.claude.id).await?.code;
        for who in [&self.claude, &self.owner] {
            for device in boss.devices(Some(&who.id)).await? {
                if device.state == "active" {
                    boss.revoke_device(&device.id).await?;
                }
            }
        }
        for client in &self.clients {
            client.shutdown();
        }
        Ok((owner_code, claude_code))
    }
}

pub(super) struct Team {
    pub(super) people: Vec<Person>,
    pub(super) owner: usize,
    pub(super) claude: usize,
    /// How its names differ from the script's.
    pub(super) naming: Naming,
    /// Groups by the script's name, with `everyone` for the org's All Members group.
    pub(super) groups: BTreeMap<String, String>,
    /// Role mailboxes by the script's address.
    pub(super) mailboxes: BTreeMap<String, RoleMailbox>,
    /// Channels by name, with their ids.
    pub(super) channels: BTreeMap<String, String>,
    pub(super) mentionable: Vec<Mentionable>,
    /// The Owner's folders and labels, by name.
    pub(super) folders: BTreeMap<String, String>,
    pub(super) labels: BTreeMap<String, String>,
    /// The issue list's id, and its milestones' ids by name.
    pub(super) issue_list: String,
    /// The team's open space, where its channels, documents and files are.
    pub(super) space: String,
    /// The org's mail domain, where its role mailboxes have outside addresses.
    pub(super) mail_domain: String,
    pub(super) milestones: BTreeMap<String, String>,
    /// The team's own people's devices; the Owner's and Claude's are the org's.
    clients: Vec<Client>,
}

impl Team {
    /// Invites and enrols the team's people, and sets the team up as they would: groups, role
    /// mailboxes, a space with its channels, an issue list, and mail from outside.
    #[allow(
        clippy::too_many_lines,
        reason = "the team's set-up in its order: people, groups, mailboxes, channels, settings"
    )]
    pub(super) async fn build(
        world: &World,
        script: &Script,
        org: &Org,
        naming: Naming,
        today: OffsetDateTime,
    ) -> anyhow::Result<Self> {
        let boss = &org.owner.account;
        let mut people: Vec<Person> = Vec::new();
        let mut clients = Vec::new();
        for (decl, name) in script.people.iter().zip(&naming.people) {
            let invited = boss.invite(name).await?;
            let label = format!("p{}", world.next_label());
            let (client, account) = enrol(world, &invited.code, &label).await?;
            clients.push(client);
            let mut person = Person {
                name: name.clone(),
                slot: decl.name.clone(),
                groups: decl.groups.clone(),
                id: invited.user,
                account,
                mailbox: String::new(),
                device: label,
            };
            own_mailbox(&mut person, &decl.title).await?;
            people.push(person);
        }
        // The Owner and Claude sit after the made-up people, as the timeline expects.
        let owner = people.len();
        let claude = owner + 1;
        people.push(org.owner.clone());
        people.push(org.claude.clone());

        // Groups, made by the Owner.
        let mut groups = BTreeMap::new();
        for name in &script.groups {
            let id = boss.create_group(&naming.group(name)).await?;
            for person in people.iter().filter(|p| p.groups.contains(name)) {
                boss.set_group_member(&id, &person.id, true).await?;
            }
            groups.insert(name.clone(), id);
        }
        groups.insert("everyone".into(), org.everyone.clone());
        let ids: BTreeSet<&str> = people.iter().map(|p| p.id.as_str()).collect();
        let directory = eventually("the team in the directory", || async {
            Ok(boss.directory().await?.filter(|d| {
                ids.iter()
                    .all(|id| d.people.iter().any(|p| p.id.as_str() == *id))
            }))
        })
        .await?;

        // Role mailboxes, made by the Owner.
        for m in &script.mailboxes {
            let group = groups.get(&m.group).context("a mailbox's group")?;
            let change = boss
                .act(
                    MAIL,
                    "mailbox.create",
                    None,
                    json!({ "address": naming.address(&m.address), "name": naming.group(&m.name), "group": group }),
                )
                .await?;
            settle_one(boss, &change).await?;
        }
        let mailboxes = eventually("the role mailboxes in the directory", || async {
            let Some(directory) = boss.directory().await? else {
                return Ok(None);
            };
            let found: BTreeMap<String, RoleMailbox> = script
                .mailboxes
                .iter()
                .filter_map(|decl| {
                    let address = naming.address(&decl.address);
                    let m = directory
                        .mailboxes
                        .iter()
                        .find(|m| m.address.as_deref() == Some(address.as_str()))?;
                    Some((
                        decl.address.clone(),
                        RoleMailbox {
                            id: m.id.clone(),
                            audience: m.audience.clone(),
                        },
                    ))
                })
                .collect();
            Ok((found.len() == script.mailboxes.len()).then_some(found))
        })
        .await?;

        let mentionable: Vec<Mentionable> = directory
            .people
            .iter()
            .filter(|p| ids.contains(p.id.as_str()))
            .filter_map(|p| {
                Some(Mentionable {
                    id: p.id.parse::<PrincipalId>().ok()?,
                    name: p.name.clone(),
                    group: false,
                })
            })
            .collect();

        // Channels, each made by its maker and joined by its members.
        // The team's open space, where every member contributes (decision 0061).
        let home_space = boss
            .create_space(
                &naming.product,
                Some(&naming.text(&script.space.description)),
                false,
            )
            .await?;
        settle_one_all(boss).await?;
        let mut channels = BTreeMap::new();
        for c in &script.channels {
            let maker = if c.by == "owner" {
                owner
            } else {
                people
                    .iter()
                    .position(|p| p.slot == c.by)
                    .with_context(|| format!("no one called {} makes a channel", c.by))?
            };
            let id = scribant_client_core::chat::new_id();
            let made = people[maker]
                .account
                .act(
                    CHAT,
                    "channel.create",
                    None,
                    json!({ "id": id, "space": home_space, "name": c.name, "kind": c.kind, "topic": naming.text(&c.topic) }),
                )
                .await?;
            settle_one(&people[maker].account, &made)
                .await
                .with_context(|| format!("{} making #{}", people[maker].name, c.name))?;
            for (i, person) in people.iter().enumerate() {
                let member = c
                    .groups
                    .iter()
                    .any(|g| g == "everyone" || person.groups.contains(g));
                if i == maker || !member {
                    continue;
                }
                let change = if c.kind == "private" {
                    people[maker]
                        .account
                        .act(
                            CHAT,
                            "channel.add",
                            None,
                            json!({ "channel": id, "principal": person.id }),
                        )
                        .await?
                } else {
                    person
                        .account
                        .act(CHAT, "channel.join", None, json!({ "channel": id }))
                        .await?
                };
                let by = if c.kind == "private" {
                    &people[maker]
                } else {
                    person
                };
                settle_one(&by.account, &change)
                    .await
                    .with_context(|| format!("{} joining #{}", person.name, c.name))?;
            }
            channels.insert(c.name.clone(), id);
        }

        let (issue_list, milestones) =
            issues(&people, owner, script, &naming, &home_space, today).await?;
        mail_from_outside(world, boss, script, &naming, &org.mail_domain, &mailboxes).await?;

        // The Owner files mail from the script's mailboxes into the first of their folders.
        if naming.is_script()
            && let Some(folder) = script
                .owner
                .folders
                .first()
                .and_then(|f| org.folders.get(f))
        {
            let file_from: Vec<String> = script
                .owner
                .file_from
                .iter()
                .filter_map(|a| mailboxes.get(a).map(|m| m.audience.clone()))
                .collect();
            boss.save_mail_rule(&MailRule {
                id: String::new(),
                from: file_from,
                subject: None,
                mailbox: None,
                folder: Some(folder.clone()),
                label: None,
                star: false,
                read: false,
            })
            .await?;
        }
        for person in &people {
            let refused = settle_all(&person.account).await?;
            if !refused.is_empty() {
                anyhow::bail!(
                    "the server refused part of the fixture's set-up: {}",
                    refused.join("; ")
                );
            }
        }
        Ok(Self {
            people,
            owner,
            claude,
            naming,
            groups,
            mailboxes,
            channels,
            mentionable,
            folders: org.folders.clone(),
            labels: org.labels.clone(),
            issue_list,
            space: home_space,
            mail_domain: org.mail_domain.clone(),
            milestones,
            clients,
        })
    }

    pub(super) fn saved(&self) -> SavedTeam {
        SavedTeam {
            product: self.naming.product.clone(),
            names: self.naming.people.clone(),
            other: self.naming.other,
            people: self.people[..self.owner]
                .iter()
                .map(Person::saved)
                .collect(),
            groups: self.groups.clone(),
            mailboxes: self
                .mailboxes
                .iter()
                .map(|(k, m)| (k.clone(), (m.id.clone(), m.audience.clone())))
                .collect(),
            channels: self.channels.clone(),
            mentionable: self
                .mentionable
                .iter()
                .map(|m| (m.id.to_string(), m.name.clone()))
                .collect(),
            issue_list: self.issue_list.clone(),
            space: self.space.clone(),
            milestones: self.milestones.clone(),
        }
    }

    /// The team as saved: its people's devices opened again, and its customers' domains
    /// served again by the fixture's DNS.
    pub(super) async fn resume(
        world: &World,
        script: &Script,
        org: &Org,
        saved: &SavedTeam,
    ) -> anyhow::Result<Self> {
        let naming = Naming::restore(script, &saved.product, saved.names.clone(), saved.other);
        publish_customers(world, script, &naming)?;
        let (clients, mut people): (Vec<Client>, Vec<Person>) = futures::future::try_join_all(
            saved
                .people
                .iter()
                .map(|person| Person::resume(world, person)),
        )
        .await?
        .into_iter()
        .unzip();
        let owner = people.len();
        let claude = owner + 1;
        people.push(org.owner.clone());
        people.push(org.claude.clone());
        let mentionable = saved
            .mentionable
            .iter()
            .map(|(id, name)| {
                Ok(Mentionable {
                    id: id.parse::<PrincipalId>().context("a saved person's id")?,
                    name: name.clone(),
                    group: false,
                })
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self {
            people,
            owner,
            claude,
            naming,
            groups: saved.groups.clone(),
            mailboxes: saved
                .mailboxes
                .iter()
                .map(|(k, (id, audience))| {
                    (
                        k.clone(),
                        RoleMailbox {
                            id: id.clone(),
                            audience: audience.clone(),
                        },
                    )
                })
                .collect(),
            channels: saved.channels.clone(),
            mentionable,
            folders: org.folders.clone(),
            labels: org.labels.clone(),
            issue_list: saved.issue_list.clone(),
            space: saved.space.clone(),
            mail_domain: org.mail_domain.clone(),
            milestones: saved.milestones.clone(),
            clients,
        })
    }

    /// The team as the timeline casts it.
    pub(super) fn members(&self) -> Vec<Member> {
        self.people
            .iter()
            .map(|p| Member {
                name: p.name.clone(),
                slot: p.slot.clone(),
                groups: p.groups.clone(),
            })
            .collect()
    }

    /// `text`, written in Markdown with `@` mentions, as a message's or mail's body, about the
    /// team's own product.
    pub(super) fn body(&self, text: &str) -> anyhow::Result<Value> {
        Ok(markdown::to_rich_text(
            &self.naming.text(text),
            &self.mentionable,
        )?)
    }

    /// Stops the team's own people's devices.
    pub(super) fn shut_down(&self) {
        for client in &self.clients {
            client.shutdown();
        }
    }
}

/// Opens `person`'s own mailbox, and sets their signature in it.
async fn own_mailbox(person: &mut Person, title: &str) -> anyhow::Result<()> {
    person.account.open_mailbox().await?;
    let account = &person.account;
    person.mailbox = eventually("a person's own mailbox", || async {
        let LiveResult::MailNavigation(nav) = account.read(LiveQuery::MailNavigation).await? else {
            return Ok(None);
        };
        Ok(nav.mailboxes.iter().find(|m| m.own).map(|m| m.id.clone()))
    })
    .await?;
    let signature = markdown::to_rich_text(&format!("{}  \n{title}", person.name), &[])?;
    person
        .account
        .set_mail_signature(&person.mailbox, Some(signature))
        .await?;
    Ok(())
}

/// A new device, enrolled with `code`.
async fn enrol(world: &World, code: &str, label: &str) -> anyhow::Result<(Client, Account)> {
    let client = device(world, label)?;
    let address = format!("{}:{}", world.endpoint.host, world.endpoint.port);
    let preview = client
        .preview(
            &address,
            world.endpoint.extra_roots.clone(),
            world.endpoint.connect_to,
        )
        .await?;
    let view = client
        .enrol(EnrolRequest {
            address,
            fingerprint: preview.fingerprint,
            code: code.to_owned(),
            device_name: "Fixture device".into(),
            extra_roots: world.endpoint.extra_roots.clone(),
            connect_to: world.endpoint.connect_to,
        })
        .await?;
    let account = client.account(&view.id)?;
    live(&account).await?;
    Ok((client, account))
}

/// The device in the fixture's folder `label`, with its secrets in files there, so that a
/// build that stopped can open it again (decision 0170).
fn device(world: &World, label: &str) -> anyhow::Result<Client> {
    let dir = world.devices().join(label);
    let secrets = Arc::new(FileSecrets::open(dir.join("secrets"))?);
    let vault = Arc::new(SoftwareVault::new(
        Arc::clone(&secrets) as Arc<dyn SecretStore>
    ));
    Ok(Client::start(ClientConfig {
        data_dir: dir,
        secrets: secrets as Arc<dyn SecretStore>,
        vault: vault as Arc<dyn KeyVault>,
        on_change: Arc::new(|_| {}),
        push_accounts: None,
    })?)
}

/// The device enrolled in the folder `label` before, opened again.
async fn reopen(world: &World, label: &str) -> anyhow::Result<(Client, Account)> {
    let client = device(world, label)?;
    let accounts = client.accounts().await?;
    let [view] = accounts.as_slice() else {
        anyhow::bail!(
            "the fixture's device {label} holds {} accounts, not one",
            accounts.len()
        );
    };
    let account = client.account(&view.id)?;
    caught_up(&account, label).await?;
    Ok((client, account))
}

/// Waits until `account`, opened again, has caught up with the server and is live, for as long
/// as catching up takes; a device the server will not let in fails at once.
async fn caught_up(account: &Account, label: &str) -> anyhow::Result<()> {
    eventually_within("a device opened again to catch up", CATCHING_UP, || async {
        let view = account.view().await?;
        match view.connection {
            ConnectionView::Live => Ok(account.directory().await?.map(|_| ())),
            ConnectionView::OrgKeyMismatch | ConnectionView::SignInRefused { .. } => {
                anyhow::bail!(
                    "the fixture's device {label} cannot sign in again: {:?}",
                    view.connection
                )
            }
            ConnectionView::Connecting
            | ConnectionView::CatchingUp
            | ConnectionView::WaitingForApproval
            | ConnectionView::Offline { .. } => Ok(None),
        }
    })
    .await
}

/// Waits until `account` is connected and holds its directory.
async fn live(account: &Account) -> anyhow::Result<()> {
    eventually("a device to be live", || async {
        let view = account.view().await?;
        Ok(
            (view.connection == ConnectionView::Live && account.directory().await?.is_some())
                .then_some(()),
        )
    })
    .await
}

/// The org's mail domain, checked against the fixture's DNS (decision 0098); empty when the
/// script has no mail from outside.
async fn mail_domain(
    world: &World,
    boss: &Account,
    script: &Script,
) -> anyhow::Result<(String, Vec<(String, String, String)>)> {
    let Some(decl) = &script.outside else {
        return Ok((String::new(), Vec::new()));
    };
    let added = boss.add_mail_domain(&decl.domain).await?;
    let mut records = Vec::new();
    for record in &added.records {
        publish(world, &record.name, &record.record_type, &record.value)?;
        records.push((
            record.name.clone(),
            record.record_type.clone(),
            record.value.clone(),
        ));
    }
    let checked = boss.check_mail_domain(&decl.domain).await?;
    if checked.verified_at.is_none() {
        let failing: Vec<String> = checked
            .records
            .iter()
            .filter(|r| r.status != "ok")
            .map(|r| {
                format!(
                    "{} {}: {}",
                    r.kind,
                    r.status,
                    r.note.clone().unwrap_or_default()
                )
            })
            .collect();
        anyhow::bail!(
            "the fixture's mail domain did not check: {}",
            failing.join("; ")
        );
    }
    Ok((decl.domain.clone(), records))
}

/// Serves one of the mail domain's records from the fixture's DNS.
fn publish(world: &World, name: &str, kind: &str, value: &str) -> anyhow::Result<()> {
    if kind == "MX" {
        world.outside.publish_mx(name, value)
    } else {
        world.outside.publish_txt(name, value);
        Ok(())
    }
}

/// An outside address at the org's mail domain for each of the team's role mailboxes, and
/// support on for those the script names (decisions 0098 and 0103). The team's customers'
/// domains are published too: those of mail held as spam with an SPF record that names another
/// sender.
async fn mail_from_outside(
    world: &World,
    boss: &Account,
    script: &Script,
    naming: &Naming,
    domain: &str,
    mailboxes: &BTreeMap<String, RoleMailbox>,
) -> anyhow::Result<()> {
    let Some(decl) = &script.outside else {
        return Ok(());
    };
    for (address, mailbox) in mailboxes {
        boss.add_mail_address(
            &format!("{}@{domain}", naming.address(address)),
            AddressFor::Mailbox(&mailbox.id),
        )
        .await?;
    }
    for (address, key) in &decl.support {
        let mailbox = mailboxes
            .get(address)
            .with_context(|| format!("support on for an unknown mailbox {address}"))?;
        let change = boss
            .act(
                MAIL,
                "mailbox.update",
                Some(&mailbox.id),
                json!({ "mailbox": mailbox.id, "support": true, "ticket_key": naming.ticket_key(key) }),
            )
            .await?;
        settle_one(boss, &change).await?;
    }
    publish_customers(world, script, naming)
}

/// The team's customers' domains, served by the fixture's DNS: those of mail held as spam
/// with an SPF record that names another sender.
fn publish_customers(world: &World, script: &Script, naming: &Naming) -> anyhow::Result<()> {
    if script.outside.is_none() {
        return Ok(());
    }
    let mut published = BTreeSet::new();
    for customer in &script.customers {
        let address = naming.customer(&customer.address);
        let domain = domain_of(&address)?;
        if published.insert(domain.to_owned()) {
            world.outside.customer_domain(domain, true)?;
        }
        if customer.gone {
            world.outside.gone(&address);
        }
    }
    for held in &script.held {
        let address = naming.customer(&held.address);
        let domain = domain_of(&address)?;
        if published.insert(domain.to_owned()) {
            world.outside.customer_domain(domain, false)?;
        }
    }
    Ok(())
}

/// The team's issue list in its space, made by the person who triages, whom the Owner makes a
/// Manager of the space so that they may; and its milestones, each due as the script says.
async fn issues(
    people: &[Person],
    owner: usize,
    script: &Script,
    naming: &Naming,
    space: &str,
    today: OffsetDateTime,
) -> anyhow::Result<(String, BTreeMap<String, String>)> {
    let decl = &script.issues;
    let lead = people
        .iter()
        .find(|p| p.slot == decl.by)
        .with_context(|| format!("no one called {} makes the issue list", decl.by))?;
    people[owner]
        .account
        .grant(space, &lead.id, "coldline.manager")
        .await?;
    settle_one_all(&people[owner].account).await?;
    let account = &lead.account;
    let list = account
        .create_issue_list(
            space,
            &naming.text(&decl.name),
            &naming.issue_key(&decl.key),
            Some(naming.text(&decl.description)),
            decl.components.clone(),
        )
        .await?;
    settle_one(account, &list).await?;
    let mut milestones = BTreeMap::new();
    for m in &decl.milestones {
        let due = (today + time::Duration::days(m.due_days))
            .date()
            .to_string();
        let id = account.create_milestone(&list, &m.name, Some(due)).await?;
        settle_one(account, &id).await?;
        milestones.insert(m.name.clone(), id);
    }
    Ok((list, milestones))
}

/// Waits until the server has answered the changes about `object`. A refusal is an error: the
/// set-up must not be refused.
pub(super) async fn settle_one(account: &Account, object: &str) -> anyhow::Result<()> {
    let refused = settle(account, Some(object)).await?;
    if !refused.is_empty() {
        anyhow::bail!(
            "the server refused part of the fixture's set-up: {}",
            refused.join("; ")
        );
    }
    Ok(())
}

/// Waits until every change on `account` has been answered; a refusal is an error.
async fn settle_one_all(account: &Account) -> anyhow::Result<()> {
    let refused = settle_all(account).await?;
    if !refused.is_empty() {
        anyhow::bail!(
            "the server refused part of the fixture's set-up: {}",
            refused.join("; ")
        );
    }
    Ok(())
}

/// Waits until every change on `account` has been answered, and returns why any were refused.
pub(super) async fn settle_all(account: &Account) -> anyhow::Result<Vec<String>> {
    settle(account, None).await
}

/// Waits until the changes `about` names, by the change's id or its object's, or every change,
/// have been answered, and the device holds the result. Refused changes are counted: the core
/// undoes most itself and keeps why (decision 0148), and the rest are discarded here.
async fn settle(account: &Account, about: Option<&str>) -> anyhow::Result<Vec<String>> {
    let mut refused = Vec::new();
    // Patience runs from the last answer, so a long queue that is moving is not given up on.
    let mut deadline = tokio::time::Instant::now() + super::PATIENCE;
    let mut left = usize::MAX;
    loop {
        let entries = account.outbox().await?;
        let mut waiting = Vec::new();
        for entry in entries
            .iter()
            .filter(|e| about.is_none_or(|a| e.id == a || e.object == a))
        {
            if entry.status == OutboxStatus::Refused {
                if let Err(error) = account.discard(&entry.id).await {
                    // The Owner and Claude play in every team, and the teams play side by side,
                    // so another team may have settled this account and discarded it first.
                    if account.outbox().await?.iter().any(|e| e.id == entry.id) {
                        return Err(error.into());
                    }
                    continue;
                }
                tracing::warn!(change = %entry.id, operation = %entry.operation, object = %entry.object, refusal = ?entry.refusal, "a fixture change was refused");
                refused.push(format!("{}: {:?}", entry.operation, entry.refusal));
            } else {
                waiting.push(entry);
            }
        }
        for undone in account.take_undone(about.map(str::to_owned)).await? {
            tracing::warn!(change = %undone.change, refusal = ?undone.refusal, "a fixture change was refused");
            refused.push(format!("{}: {:?}", undone.operation, undone.refusal));
        }
        if waiting.is_empty() {
            break;
        }
        if waiting.len() < left {
            left = waiting.len();
            deadline = tokio::time::Instant::now() + super::PATIENCE;
        } else if tokio::time::Instant::now() >= deadline {
            let first = waiting
                .first()
                .map(|e| format!("{} ({:?})", e.operation, e.status));
            anyhow::bail!(
                "timed out waiting for the server to answer {} changes, first {}",
                waiting.len(),
                first.unwrap_or_default()
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    Ok(refused)
}
