//! What the day measured, and the summary CI shows: a table in the log, and the same in the
//! job's summary when `GITHUB_STEP_SUMMARY` names one.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use super::Settings;
use super::server::memory;

/// The labels that time a change from when it is made until the server answers it.
const CHANGES: [&str; 10] = [
    "post in team",
    "post in #home",
    "post in #random",
    "direct message",
    "mark read",
    "send mail",
    "read mail",
    "file an issue",
    "move an issue",
    "comment on an issue",
];

/// Whether `label` times a change, on a light device or on the client core.
pub fn is_change(label: &str) -> bool {
    let label = label.strip_suffix(" (core)").unwrap_or(label);
    CHANGES.contains(&label) || label == "edit a document"
}

/// Whether `label` times what a person on the client core did.
fn on_core(label: &str) -> bool {
    label.ends_with(" (core)") || label == "edit a document"
}

/// The `p`th percentile of `times`, nearest rank; zero for none.
pub fn percentile(times: &[Duration], p: usize) -> Duration {
    if times.is_empty() {
        return Duration::ZERO;
    }
    let mut sorted = times.to_vec();
    sorted.sort_unstable();
    let rank = (p * sorted.len()).div_ceil(100).clamp(1, sorted.len());
    sorted[rank - 1]
}

/// The most memory the server and this process (the people's devices) held, in KiB.
#[derive(Clone, Copy, Default)]
pub struct Peaks {
    pub server_kib: Option<u64>,
    pub devices_kib: Option<u64>,
}

/// Samples the server's and this process's memory twice a second, keeping the peaks.
pub struct Sampler {
    server: Arc<AtomicU64>,
    devices: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
    pid: u32,
}

impl Sampler {
    pub fn start(pid: u32) -> Self {
        let (server, devices) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let stop = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn({
            let (server, devices, stop) =
                (Arc::clone(&server), Arc::clone(&devices), Arc::clone(&stop));
            async move {
                while !stop.load(Ordering::SeqCst) {
                    if let Some((now, _)) = memory(pid) {
                        server.fetch_max(now, Ordering::SeqCst);
                    }
                    if let Some((now, _)) = memory(std::process::id()) {
                        devices.fetch_max(now, Ordering::SeqCst);
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        });
        Self {
            server,
            devices,
            stop,
            task,
            pid,
        }
    }

    /// The peaks so far.
    pub fn peaks(&self) -> Peaks {
        let known = |v: u64| (v > 0).then_some(v);
        Peaks {
            server_kib: known(self.server.load(Ordering::SeqCst)),
            devices_kib: known(self.devices.load(Ordering::SeqCst)),
        }
    }

    /// Stops sampling; the peaks, with the system's own where it keeps them (Linux).
    pub async fn stop(self) -> Peaks {
        self.stop.store(true, Ordering::SeqCst);
        let mut peaks = self.peaks();
        let _ = self.task.await;
        if let Some((_, Some(peak))) = memory(self.pid) {
            peaks.server_kib = Some(peak);
        }
        if let Some((_, Some(peak))) = memory(std::process::id()) {
            peaks.devices_kib = Some(peak);
        }
        peaks
    }
}

/// What the server logged.
pub struct ServerLog {
    pub errors: usize,
    pub warnings: usize,
    /// Calls that waited too long for a database connection (decision 0169).
    pub pool_timeouts: usize,
    /// The first few errors and warnings, to show.
    pub first: Vec<String>,
}

impl ServerLog {
    pub fn read(path: &std::path::Path) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut log = Self {
            errors: 0,
            warnings: 0,
            pool_timeouts: 0,
            first: Vec::new(),
        };
        for line in text.lines() {
            let error = line.contains(" ERROR ");
            let warning = line.contains(" WARN ");
            log.errors += usize::from(error);
            log.warnings += usize::from(warning);
            log.pool_timeouts += usize::from(line.contains("pool timed out"));
            if (error || warning) && log.first.len() < 10 {
                log.first.push(line.to_owned());
            }
        }
        log
    }
}

pub struct Summary<'a> {
    pub settings: &'a Settings,
    /// How many people ran the client core.
    pub on_core: usize,
    pub set_up_in: Duration,
    pub enrolment: BTreeMap<&'static str, Vec<Duration>>,
    pub ran_for: Duration,
    pub acts: u64,
    pub timings: BTreeMap<&'static str, Vec<Duration>>,
    /// The memory held once everyone was enrolled, before the day began.
    pub at_rest: Peaks,
    pub peaks: Peaks,
    pub postgres: Option<String>,
    pub log: &'a ServerLog,
    pub errors: Vec<String>,
    /// Presence watches the server had not answered when the day ended.
    pub watches_waiting: u64,
}

fn ms(d: Duration) -> String {
    format!("{}", d.as_millis())
}

fn mib(kib: Option<u64>) -> String {
    kib.map_or_else(|| "?".into(), |k| format!("{}", k / 1024))
}

impl Summary<'_> {
    /// The summary as a Markdown table, which reads as well in a log as on GitHub.
    fn markdown(&self) -> String {
        let s = self.settings;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "### Load test: {} people for {} s, {} of them on the client core\n",
            s.people,
            self.ran_for.as_secs(),
            self.on_core,
        );
        #[allow(clippy::cast_precision_loss, reason = "a rate to show")]
        let rate = self.acts as f64 / self.ran_for.as_secs_f64().max(1.0);
        let _ = writeln!(
            out,
            "{} acts, {rate:.1} a second (each person every {:.0} s on average); set up in {} s; \
             {} teams of {}.\n",
            self.acts,
            s.pace.as_secs_f64(),
            self.set_up_in.as_secs(),
            s.people.div_ceil(s.team_size),
            s.team_size,
        );
        let _ = writeln!(out, "| What | Count | p50 ms | p95 ms | max ms |");
        let _ = writeln!(out, "| --- | ---: | ---: | ---: | ---: |");
        let (mut light, mut core) = (Vec::new(), Vec::new());
        for (label, times) in self.enrolment.iter().chain(&self.timings) {
            if is_change(label) {
                if on_core(label) {
                    &mut core
                } else {
                    &mut light
                }
                .extend(times.iter().copied());
            }
            let _ = writeln!(
                out,
                "| {label} | {} | {} | {} | {} |",
                times.len(),
                ms(percentile(times, 50)),
                ms(percentile(times, 95)),
                ms(times.iter().max().copied().unwrap_or_default()),
            );
        }
        for (what, times) in [("light devices", &light), ("client cores", &core)] {
            let _ = writeln!(
                out,
                "| **every change, sent → answered, {what}** | {} | {} | **{}** | {} |",
                times.len(),
                ms(percentile(times, 50)),
                ms(percentile(times, 95)),
                ms(times.iter().max().copied().unwrap_or_default()),
            );
        }
        let _ = writeln!(
            out,
            "\n| Memory, MiB | Enrolled, at rest | Peak |\n| --- | ---: | ---: |"
        );
        let _ = writeln!(
            out,
            "| Server | {} | {} |",
            mib(self.at_rest.server_kib),
            mib(self.peaks.server_kib)
        );
        let _ = writeln!(
            out,
            "| The people's devices (the test) | {} | {} |",
            mib(self.at_rest.devices_kib),
            mib(self.peaks.devices_kib)
        );
        let _ = writeln!(
            out,
            "\nPostgreSQL at the end: {}. Server log: {} errors, {} warnings, {} pool timeouts. \
             Errors and refusals in the workload: {}.",
            self.postgres.as_deref().unwrap_or("?"),
            self.log.errors,
            self.log.warnings,
            self.log.pool_timeouts,
            self.errors.len(),
        );
        let _ = writeln!(
            out,
            "\nPresence watches still waiting when the day ended: {}.",
            self.watches_waiting
        );
        for line in &self.log.first {
            let _ = writeln!(out, "\n    {line}");
        }
        for error in self.errors.iter().take(10) {
            let _ = writeln!(out, "\n- {error}");
        }
        out
    }

    pub fn print(&self) {
        let text = self.markdown();
        println!("\n{text}");
        if let Ok(path) = std::env::var("GITHUB_STEP_SUMMARY") {
            use std::io::Write as _;
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(path) {
                let _ = writeln!(file, "{text}");
            }
        }
    }
}
