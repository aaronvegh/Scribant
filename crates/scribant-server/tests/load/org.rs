//! The org as its people set it up before the day starts: everyone enrolled and live, teams
//! with channels of their own, a channel half the org has joined, an issue list, a document
//! for each team, and each person's direct conversations with the teammates beside them.
//!
//! The first few people of each team run the client core, Ada among them; the rest are on
//! light devices.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use scribant_client_core::Account;
use scribant_client_core::view::OutboxStatus;
use scribant_model::ObjectId;
use serde_json::json;
use tokio::time::Instant;

use super::light::Threads;
use super::people::{PATIENCE, Person};
use super::server::Instance;
use super::{Settings, Timings};

pub const CHAT: &str = "coldline.chat";
pub const MAIL: &str = "coldline.mail";
pub const ISSUES: &str = "coldline.issues";

/// How many devices enrol at once: a morning when everyone signs in, not all in one instant.
const ENROLLING_AT_ONCE: usize = 16;

pub struct Team {
    /// Its people, by their place in the org.
    pub members: Vec<usize>,
    /// Its channel, which its people have joined.
    pub channel: String,
    /// Its document, which its people edit.
    pub document: String,
}

pub struct Org {
    pub people: Vec<Arc<Person>>,
    pub teams: Vec<Team>,
    /// The org's #home, which everyone is in (decision 0061).
    pub home: String,
    /// A channel the people at odd places have joined: half the org.
    pub random: String,
    /// The issue list, where anyone may file.
    pub issues: String,
    /// Each person's direct conversations: with whom, and its id.
    pub directs: Vec<Vec<(usize, String)>>,
}

impl Org {
    /// Whether the person at `index` has joined #random.
    pub const fn in_random(index: usize) -> bool {
        index % 2 == 1
    }
}

/// Invites and enrols everyone, then sets the org up. Records how long each enrolment took.
pub async fn build(
    instance: &Instance,
    settings: &Settings,
    timings: &Timings,
    threads: &Threads,
) -> Org {
    let teams = settings.people.div_ceil(settings.team_size);
    let full_in_each = settings.full.div_ceil(teams);
    let mut people = Vec::with_capacity(settings.people);
    let mut codes = Vec::with_capacity(settings.people);
    for index in 0..settings.people {
        let team = index / settings.team_size;
        let (name, user, code) = if index == 0 {
            let ada = instance.ada.actor();
            instance
                .store
                .personal_mailbox(&instance.ada, ada)
                .await
                .unwrap();
            ("Ada".to_owned(), ada, instance.ada_code.clone())
        } else {
            let name = format!("Person {index:03}");
            let (user, code) = instance.invite(&name).await;
            (name, user, code)
        };
        let full = index == 0 || index % settings.team_size < full_in_each;
        people.push(Arc::new(Person::new(
            instance, index, name, user, team, full,
        )));
        codes.push(code);
    }
    // Ada first, then everyone else, a few at a time. A light device starts with the scopes a
    // core starts with: the Direct, Mail and Attachments containers, and #home (decision 0184).
    let started = Instant::now();
    people[0].enrol(instance, &codes[0]).await;
    timings.record("enrol", started.elapsed());
    let (_, ada) = people[0].account().unwrap();
    let home: ObjectId = ada
        .directory()
        .await
        .unwrap()
        .unwrap()
        .home
        .unwrap()
        .channel
        .parse()
        .unwrap();
    let store = &instance.store;
    let scopes = vec![
        store.direct_container(&instance.ada).await.unwrap().id,
        store.mail_container(&instance.ada).await.unwrap().id,
        store.attachments_container(&instance.ada).await.unwrap().id,
        home,
    ];
    let (light, scopes) = (&instance.for_light(), &scopes);
    futures::stream::iter(people.iter().zip(&codes).skip(1))
        .for_each_concurrent(ENROLLING_AT_ONCE, |(person, code)| async move {
            let started = Instant::now();
            if person.light.is_some() {
                person
                    .enrol_light(threads, light, code, scopes.clone())
                    .await;
                timings.record("enrol (light)", started.elapsed());
            } else {
                person.enrol(instance, code).await;
                timings.record("enrol", started.elapsed());
            }
        })
        .await;

    // Ada makes an open space for the work, with the channels, the issue list and the
    // documents in it. Everyone is an Editor there, so that each may change what others wrote;
    // an open space alone makes them Contributors (decision 0061).
    let directory = ada.directory().await.unwrap().unwrap();
    let home = directory.home.unwrap();
    let everyone = directory
        .groups
        .iter()
        .find(|g| g.everyone)
        .unwrap()
        .id
        .clone();
    let space = ada
        .create_space("Work", Some("Where the teams work"), false)
        .await
        .unwrap();
    settled(&ada).await.unwrap();
    ada.grant(&space, &everyone, "coldline.editor")
        .await
        .unwrap();
    settled(&ada).await.unwrap();
    let make_channel = async |name: &str| {
        let id = scribant_client_core::chat::new_id();
        ada.act(
            CHAT,
            "channel.create",
            None,
            json!({ "id": id, "space": space, "name": name, "kind": "open", "topic": format!("All about {name}") }),
        )
        .await
        .unwrap();
        id
    };
    let random = make_channel("random").await;
    let mut channels = Vec::new();
    for team in 0..teams {
        channels.push(make_channel(&format!("team-{team:02}")).await);
    }
    let issues = ada
        .create_issue_list(&space, "Bugs", "BUG", None, Vec::new())
        .await
        .unwrap();
    let mut documents = Vec::new();
    for team in 0..teams {
        documents.push(
            ada.create_document(&space, &format!("Team {team:02} notes"))
                .await
                .unwrap(),
        );
    }
    settled(&ada).await.unwrap();
    let teams: Vec<Team> = channels
        .into_iter()
        .zip(documents)
        .enumerate()
        .map(|(team, (channel, document))| Team {
            members: (0..settings.people)
                .filter(|i| i / settings.team_size == team)
                .collect(),
            channel,
            document,
        })
        .collect();

    // Each person opens Mail, joins their team's channel and perhaps #random, and opens a
    // direct conversation with the next person in their team.
    let mut directs: Vec<Vec<(usize, String)>> = vec![Vec::new(); settings.people];
    let mut opened = Vec::new();
    for team in &teams {
        for pair in team.members.windows(2) {
            let id = scribant_client_core::chat::new_id();
            directs[pair[0]].push((pair[1], id.clone()));
            directs[pair[1]].push((pair[0], id.clone()));
            opened.push((pair[0], pair[1], id));
        }
    }
    let (teams_ref, people_ref, random_ref, opened_ref, issues_ref) =
        (&teams, &people, &random, &opened, &issues);
    futures::stream::iter(people.iter())
        .for_each_concurrent(ENROLLING_AT_ONCE, |person| async move {
            let team = &teams_ref[person.team];
            if let Some(device) = &person.light {
                let id = |s: &str| s.parse::<ObjectId>().unwrap();
                device.act(MAIL, "mailbox.open", &json!({})).await.unwrap();
                device
                    .act(CHAT, "channel.join", &json!({ "channel": team.channel }))
                    .await
                    .unwrap();
                device.add_scope(id(&team.channel)).unwrap();
                device.watch(id(&team.channel)).unwrap();
                if Org::in_random(person.index) {
                    device
                        .act(CHAT, "channel.join", &json!({ "channel": random_ref }))
                        .await
                        .unwrap();
                    device.add_scope(id(random_ref)).unwrap();
                }
                device.add_scope(id(issues_ref)).unwrap();
                for (_, with, id) in opened_ref.iter().filter(|(by, ..)| *by == person.index) {
                    device
                        .act(
                            CHAT,
                            "direct.open",
                            &json!({ "id": id, "participants": [people_ref[*with].id.to_string()] }),
                        )
                        .await
                        .unwrap();
                }
                return;
            }
            let (_, account) = person.account().unwrap();
            account.open_mailbox().await.unwrap();
            if person.index != 0 {
                join(&account, &team.channel).await;
                if Org::in_random(person.index) {
                    join(&account, random_ref).await;
                }
            }
            for (_, with, id) in opened_ref.iter().filter(|(by, ..)| *by == person.index) {
                account
                    .act(
                        CHAT,
                        "direct.open",
                        None,
                        json!({ "id": id, "participants": [people_ref[*with].id.to_string()] }),
                    )
                    .await
                    .unwrap();
            }
            settled(&account).await.unwrap();
        })
        .await;
    let org = Org {
        people,
        teams,
        home: home.channel,
        random,
        issues,
        directs,
    };
    caught_up(&org).await;
    org
}

async fn join(account: &Account, channel: &str) {
    account
        .act(CHAT, "channel.join", None, json!({ "channel": channel }))
        .await
        .unwrap();
}

/// Waits until every device has caught up with everything done so far, so that the day starts
/// quiet.
async fn caught_up(org: &Org) {
    let cursor = async |person: &Person| match &person.light {
        Some(device) => device.cursor(),
        None => person.account().unwrap().1.view().await.unwrap().cursor,
    };
    let mut newest = 0;
    for person in &org.people {
        newest = newest.max(cursor(person).await);
    }
    let deadline = Instant::now() + PATIENCE * 5;
    for person in &org.people {
        while cursor(person).await < newest {
            assert!(
                Instant::now() < deadline,
                "{}'s device never caught up before the day began",
                person.name
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

/// Waits until the server has answered everything in `account`'s outbox. A refusal is an
/// error, with why.
pub async fn settled(account: &Account) -> Result<(), String> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let entries = account.outbox().await.map_err(|e| e.to_string())?;
        if let Some(refused) = entries.iter().find(|e| e.status == OutboxStatus::Refused) {
            return Err(format!(
                "{} refused: {:?}",
                refused.operation, refused.refusal
            ));
        }
        if !entries.iter().any(|e| e.status == OutboxStatus::Pending) {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "{} changes were never answered",
                entries
                    .iter()
                    .filter(|e| e.status == OutboxStatus::Pending)
                    .count()
            ));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
