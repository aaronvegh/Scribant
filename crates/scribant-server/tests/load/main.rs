//! The server under load (spec 1.2, decision 0173): it is built to be solid at 50 people and
//! is tested to 200, and this test holds it there.
//!
//! The real server binary runs in a process of its own against a real PostgreSQL in Docker.
//! Each of 200 people is enrolled on a device of their own, all of them connected and live at
//! once. Forty run the client core as the app runs it; the rest are light devices, which sign
//! in, sync and act through the same calls but keep nothing, since 200 cores in one process
//! wait on each other far more than on the server (see `light`). For a few minutes each does what a team
//! does, at a pace far above a working day's: posting in their team's channel, in #home to
//! everyone and in #random to half the org, writing to teammates directly, reading, sending
//! and reading mail, filing, moving and commenting on issues, editing their team's document,
//! searching, and now and then quitting the app and opening it again.
//!
//! It fails on any error or refusal, on a change the server is slow to answer, a message slow
//! to reach another member's device or a presence watch slow to be answered (at the 95th
//! percentile, with a looser bound for the setting up, when every device watches at once), on a
//! watch never answered, on the server waiting for a database connection,
//! and on the server's memory. It prints a summary, which CI shows.
//!
//! It is left out of the ordinary test run, as it takes minutes; CI runs it in a job of its
//! own, on main after a change to the server and every night (`scripts/ci/load-test.sh`).
//! `LOAD_PEOPLE`, `LOAD_FULL`, `LOAD_SECONDS` and `LOAD_PACE` change its size, how many run
//! the client core, its length, and the mean seconds between one person's acts.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    clippy::missing_panics_doc,
    unreachable_pub,
    missing_docs,
    reason = "a load test"
)]

mod light;
mod org;
mod people;
mod report;
mod server;
mod workload;

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::time::Instant;

/// The bounds the server is held to at 200 people: what CI's runners measured, with a margin
/// (spec 1.2).
const COMMITTED_P95: Duration = Duration::from_millis(3000);
const FAN_OUT_P95: Duration = Duration::from_millis(3000);
/// Watching who is online, during the day.
const PRESENCE_P95: Duration = Duration::from_millis(3000);
/// And when every device watches at once, as after a restart: the first watch of each channel
/// then works out everyone's access to it (spec 5.8). CI's runner measured 11 to 12 seconds.
const PRESENCE_SETUP_P95: Duration = Duration::from_secs(30);
const SERVER_MEMORY_MIB: u64 = 1024;

pub struct Settings {
    pub people: usize,
    /// How many run the client core; the rest are on light devices.
    pub full: usize,
    pub team_size: usize,
    /// How long the day lasts.
    pub length: Duration,
    /// The mean time between one person's acts.
    pub pace: Duration,
}

impl Settings {
    fn from_env() -> Self {
        let number = |name: &str, default: f64| -> f64 {
            std::env::var(name).ok().map_or(default, |v| {
                v.parse()
                    .unwrap_or_else(|_| panic!("{name} is not a number"))
            })
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a count of people"
        )]
        let (people, full) = (
            number("LOAD_PEOPLE", 200.0) as usize,
            number("LOAD_FULL", 40.0) as usize,
        );
        assert!(people >= 2, "LOAD_PEOPLE must be at least 2");
        Self {
            people,
            full,
            team_size: 20,
            length: Duration::from_secs_f64(number("LOAD_SECONDS", 180.0)),
            pace: Duration::from_secs_f64(number("LOAD_PACE", 10.0)),
        }
    }
}

/// How long each kind of thing took.
#[derive(Default)]
pub struct Timings(Mutex<BTreeMap<&'static str, Vec<Duration>>>);

impl Timings {
    pub fn record(&self, label: &'static str, took: Duration) {
        self.0.lock().unwrap().entry(label).or_default().push(took);
    }

    pub fn take(&self) -> BTreeMap<&'static str, Vec<Duration>> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

/// What the day did: its timings, its acts, and what went wrong.
#[derive(Default)]
pub struct Record {
    timings: Timings,
    acts: AtomicU64,
    errors: Mutex<Vec<String>>,
}

impl Record {
    pub fn time(&self, label: &'static str, took: Duration) {
        self.timings.record(label, took);
    }

    pub fn acted(&self) {
        self.acts.fetch_add(1, Ordering::Relaxed);
    }

    pub fn error(&self, what: String) {
        self.errors.lock().unwrap().push(what);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "minutes long: CI runs it in a job of its own (scripts/ci/load-test.sh)"]
async fn two_hundred_people_through_a_busy_day() {
    let settings = Settings::from_env();
    let began = Instant::now();
    let mut instance = server::Instance::start().await;
    let memory = report::Sampler::start(instance.pid());

    let setup = Timings::default();
    let threads = light::Threads::start();
    let org = org::build(&instance, &settings, &setup, &threads).await;
    let set_up_in = began.elapsed();
    let at_rest = memory.peaks();

    let record = Record::default();
    let day = workload::Day::new(&org, &settings, &record);
    let (done, watching) = tokio::sync::watch::channel(false);
    let started = Instant::now();
    let until = started + settings.length;
    let watchers = futures::future::join_all(org.people.iter().map(|p| day.watch(p, &watching)));
    let days = async {
        futures::future::join_all(org.people.iter().map(|p| day.live(p, until))).await;
        // Then the messages still on their way are given time to arrive.
        done.send(true).unwrap();
    };
    tokio::join!(watchers, days);
    let ran_for = started.elapsed();
    assert!(instance.running(), "the server stopped under load");
    let mut watches_waiting = 0;
    for person in &org.people {
        let Some(device) = &person.light else {
            continue;
        };
        if let Some(why) = device.ended() {
            record.error(format!("the server ended {}'s sync: {why}", person.name));
        }
        // A watch is the setting up's if it was sent then, whenever it was answered.
        let (answered, waiting) = device.watches();
        for (sent, took) in answered {
            if sent < started {
                setup.record("watch presence, setting up", took);
            } else {
                record.time("watch presence", took);
            }
        }
        watches_waiting += waiting;
    }
    let peaks = memory.stop().await;
    let postgres = instance.postgres_usage();
    for person in &org.people {
        person.shut_down().await;
    }

    let log = report::ServerLog::read(&instance.log);
    let summary = report::Summary {
        settings: &settings,
        on_core: org.people.iter().filter(|p| p.light.is_none()).count(),
        set_up_in,
        enrolment: setup.take(),
        ran_for,
        acts: record.acts.load(Ordering::Relaxed),
        timings: record.timings.take(),
        at_rest,
        peaks,
        postgres,
        log: &log,
        errors: record.errors.lock().unwrap().clone(),
        watches_waiting,
    };
    summary.print();

    let mut failures = Vec::new();
    if !summary.errors.is_empty() {
        failures.push(format!(
            "{} errors or refusals, first: {}",
            summary.errors.len(),
            summary.errors[0]
        ));
    }
    if log.pool_timeouts > 0 {
        failures.push(format!(
            "the server waited too long for a database connection {} times",
            log.pool_timeouts
        ));
    }
    if log.errors > 0 {
        failures.push(format!("the server logged {} errors", log.errors));
    }
    let all_committed: Vec<Duration> = summary
        .timings
        .iter()
        .filter(|(label, _)| report::is_change(label))
        .flat_map(|(_, t)| t.iter().copied())
        .collect();
    let committed = report::percentile(&all_committed, 95);
    if committed > COMMITTED_P95 {
        failures.push(format!(
            "changes were answered in {committed:?} at the 95th percentile, over {COMMITTED_P95:?}"
        ));
    }
    // To a light device and to a client core alike.
    let fan_outs: Vec<Duration> = ["fan-out", "fan-out to a core"]
        .iter()
        .filter_map(|label| summary.timings.get(label))
        .flatten()
        .copied()
        .collect();
    let fan_out = report::percentile(&fan_outs, 95);
    if fan_out > FAN_OUT_P95 {
        failures.push(format!(
            "messages reached others in {fan_out:?} at the 95th percentile, over {FAN_OUT_P95:?}"
        ));
    }
    for (label, bound) in [
        ("watch presence", PRESENCE_P95),
        ("watch presence, setting up", PRESENCE_SETUP_P95),
    ] {
        let times = summary
            .timings
            .get(label)
            .or_else(|| summary.enrolment.get(label));
        let p95 = times.map_or(Duration::ZERO, |t| report::percentile(t, 95));
        if p95 > bound {
            failures.push(format!(
                "presence ({label}) was answered in {p95:?} at the 95th percentile, over {bound:?}"
            ));
        }
    }
    if summary.watches_waiting > 0 {
        failures.push(format!(
            "{} presence watches were never answered",
            summary.watches_waiting
        ));
    }
    if let Some(server) = summary.peaks.server_kib
        && server / 1024 > SERVER_MEMORY_MIB
    {
        failures.push(format!(
            "the server held {} MiB, over {SERVER_MEMORY_MIB} MiB",
            server / 1024
        ));
    }
    let _ = std::fs::remove_dir_all(&instance.dir);
    assert!(
        failures.is_empty(),
        "the server did not hold up:\n- {}",
        failures.join("\n- ")
    );
}
