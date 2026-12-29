//! `scribant fixtures`: builds an org with three months of history into an empty install
//! (decision 0071), or at `--scale large`, many teams with two years of it (decision 0167).
//!
//! The real server runs in this process, on a clock that starts when the history does and that
//! only this command moves. Each team's people are real clients, each on an enrolled device of
//! their own, talking to that server over the real protocol. The script in `fixtures/team.toml`
//! is laid out as a timeline for each team; each act is carried out at its time, the teams side
//! by side, and the server's jobs run as the clock passes them. At the end the clock reaches
//! today, the Owner's and Claude's devices from the fixture are revoked, and the command prints
//! a code for each to enrol their real device.
//!
//! With `--state`, the fixture keeps its devices and how far it got in a folder of its own, and
//! a build that stopped goes on from there when the same command is run again (decision 0170).

mod make;
mod outside;
mod plan;
mod play;
mod progress;
mod random;
mod team;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context as _, bail};
use scribant_client_core::Endpoint;
use scribant_model::{Clock, PublicKey, SetClock, SystemClock};
use scribant_server::config::Tls;
use scribant_server::secrets::{MasterKey, Passphrase};
use scribant_server::{Config, Server};
use scribant_store::Store;
use time::{OffsetDateTime, UtcOffset};

/// How long anything may take to reach a device.
const PATIENCE: Duration = Duration::from_mins(1);

/// How long the server's jobs may go without one finishing or another being queued before the
/// fixture gives up on them: longer than the server lets one job run (4 minutes).
const STALLED: Duration = Duration::from_mins(5);

#[derive(clap::Args)]
pub(crate) struct Args {
    /// The server's configuration file. Its database and file storage must be empty.
    #[arg(long, env = "SCRIBANT_CONFIG")]
    config: PathBuf,
    /// The org address, such as scribant.example.org.
    #[arg(long)]
    host: String,
    /// The org's name.
    #[arg(long)]
    org_name: String,
    /// The Owner's name.
    #[arg(long)]
    owner_name: String,
    /// Claude's name in the org.
    #[arg(long, default_value = "Claude")]
    claude_name: String,
    /// `team` for about 15 people and three months of busy work; `small` for each of the
    /// script's conversations once over the same three months, for tests; `large` for many
    /// teams as busy as `team`, over years, for measuring (decision 0167).
    #[arg(long, default_value = "team")]
    scale: String,
    /// At `--scale large`, how many teams.
    #[arg(long, default_value_t = 16)]
    teams: usize,
    /// At `--scale large`, how many years of history.
    #[arg(long, default_value_t = 1)]
    years: i64,
    /// At `--scale large`, how many days of history instead of `--years`, for tests.
    #[arg(long)]
    days: Option<i64>,
    /// The team's offset from UTC in hours, for its working day.
    #[arg(long, default_value_t = -5, allow_hyphen_values = true)]
    utc_offset: i8,
    /// The seed: the same one builds the same org.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// A folder of the fixture's own, where it keeps its devices and how far it got. A build
    /// that stops, by an error or Ctrl-C, goes on from there when the same command is run
    /// again (decision 0170); the folder is removed when the build finishes. Without it, the
    /// fixture uses a temporary folder, and a build that stops must start again.
    #[arg(long)]
    state: Option<PathBuf>,
    /// For a build kept with `--state` that stopped: ends its history at the day it was saved,
    /// rather than playing the rest, and finishes the org as of then (decision 0171).
    #[arg(long, requires = "state")]
    end_here: bool,
}

/// What the command made, for its caller and its tests.
pub(crate) struct Made {
    pub(crate) key: scribant_model::PublicKey,
    pub(crate) owner_code: String,
    pub(crate) claude_code: String,
    /// The Owner's user id, for `scribant owner-code` should their code lapse.
    pub(crate) owner_id: String,
    /// Why changes were refused, each with how many times.
    pub(crate) refused: std::collections::BTreeMap<String, usize>,
    /// How many messages the team sent outside reached the customers' server.
    pub(crate) reached_outside: usize,
}

pub(crate) async fn command(args: &Args) -> anyhow::Result<()> {
    // The server's warnings, and more with RUST_LOG, go to standard error.
    let _telemetry = scribant_server::telemetry::init(
        &std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".to_owned()),
        None,
    )?;
    let made = run(args).await?;
    println!("host: {}", args.host.to_ascii_lowercase());
    crate::show_key(&made.key);
    println!(
        "owner ({}) enrolment code: {}",
        args.owner_name, made.owner_code
    );
    println!("{} enrolment code: {}", args.claude_name, made.claude_code);
    println!(
        "owner ({}) user id, for `scribant owner-code` if the code lapses: {}",
        args.owner_name, made.owner_id
    );
    println!(
        "{} messages reached the customers' mail server",
        made.reached_outside
    );
    let refused: usize = made.refused.values().sum();
    if refused > 0 {
        println!("{refused} of the fixture's changes were refused by the server and left out:");
        for (why, n) in &made.refused {
            println!("  {n} × {why}");
        }
    }
    Ok(())
}

#[allow(
    clippy::too_many_lines,
    reason = "the build in its order: begun or gone on with, set up, played, finished, handed over"
)]
pub(crate) async fn run(args: &Args) -> anyhow::Result<Made> {
    let (scale, teams) = scale(args)?;
    let offset = UtcOffset::from_hms(args.utc_offset, 0, 0).context("--utc-offset")?;
    let config = Config::load(&args.config)?;
    let wanted = progress::Build {
        host: args.host.to_ascii_lowercase(),
        org_name: args.org_name.clone(),
        owner_name: args.owner_name.clone(),
        claude_name: args.claude_name.clone(),
        scale: args.scale.clone(),
        teams,
        days: scale.days,
        utc_offset: args.utc_offset,
        seed: args.seed,
    };
    let (folder, kept) = args.state.as_ref().map_or_else(
        || {
            (
                std::env::temp_dir().join(format!("scribant-fixtures-{}", std::process::id())),
                false,
            )
        },
        |folder| (folder.clone(), true),
    );
    std::fs::create_dir_all(&folder)?;
    let saved = progress::Saved::load(&folder)?;
    if let Some(saved) = &saved
        && saved.build != wanted
    {
        bail!(
            "{} holds a build of another org ({:?}); run the command that began it, or remove the folder and clear the install to begin again",
            folder.display(),
            saved.build
        );
    }
    if args.end_here && saved.is_none() {
        bail!(
            "--end-here ends a build that was saved, and {} holds none",
            folder.display()
        );
    }
    // Where the history ends: today, as it was when the build began, unless it was ended
    // short where it was saved.
    let ended = saved
        .as_ref()
        .and_then(|s| s.ended.or_else(|| args.end_here.then_some(s.clock)));
    let (start, today) = saved.as_ref().map_or_else(
        || {
            let today = SystemClock.now();
            (
                today - time::Duration::days(scale.days) - time::Duration::hours(1),
                today,
            )
        },
        |saved| (saved.start, saved.today),
    );
    let clock = Arc::new(SetClock::new(saved.as_ref().map_or(start, |s| s.clock)));
    let store = Store::connect_with(&config.database_url, config.database_connections)
        .await
        .context("connecting to the database")?
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
    let opened = open_org(args, &config, &store, saved.as_ref(), &folder).await?;
    let world = World::start(
        &config,
        store,
        Arc::clone(&clock),
        &folder,
        &args.host,
        teams,
        saved.as_ref().map(|s| (s.port, s.devices)),
    )
    .await?;
    if kept {
        world.stop_on_ctrl_c();
    }
    let keep = Saver {
        folder: kept.then(|| folder.clone()),
        build: wanted,
        start,
        today,
        org_id: opened.org_id,
        signing_key: opened.key.as_bytes().to_vec(),
        reached_before: saved.as_ref().map_or(0, |s| s.reached_outside),
        ended,
    };
    let result = async {
        let script = plan::Script::parse(include_str!("fixtures/team.toml"))?;
        let (org, built, players, all_played) = set_up(
            &world,
            &script,
            args,
            teams,
            start,
            today,
            saved,
            opened.owner_code,
        )
        .await?;
        let span = plan::Span {
            start: start + time::Duration::hours(1),
            end: today,
            offset,
        };
        let timelines = timelines(&script, &built, span, scale, args.seed);
        let mut players: Vec<play::Player> = match players {
            Some(players) => {
                if players.len() != built.len() {
                    bail!(
                        "the saved build has {} teams' progress for {} teams",
                        players.len(),
                        built.len()
                    );
                }
                built
                    .iter()
                    .zip(players)
                    .map(|(team, player)| play::Player::resume(&world, team, player))
                    .collect::<anyhow::Result<_>>()?
            }
            None => built
                .iter()
                .map(|team| play::Player::new(&world, team))
                .collect(),
        };
        let save = |players: &[play::Player<'_>], done: bool| {
            keep.save(&world, &org, &built, players, done)
        };
        let end = ended.unwrap_or(today);
        if let Some(ended) = ended {
            eprintln!("ending the history at {}, where it was saved", ended.date());
        }
        let all_played = all_played || ended.is_some();
        save(&players, all_played)?;
        if !all_played {
            play_side_by_side(&world, &mut players, &timelines, &|p| save(p, false))
                .await
                .map_err(|e| keep.stopped(e))?;
            world.move_to(today).await.map_err(|e| keep.stopped(e))?;
            save(&players, true)?;
        }
        for i in 0..players.len() {
            let (Some(player), Some(timeline)) = (players.get_mut(i), timelines.get(i)) else {
                continue;
            };
            // The scheduled mail is still to come when the org is handed over, however long
            // ago its history ended.
            let finished = player
                .finish(&script, timeline, end, SystemClock.now().max(end))
                .await;
            save(&players, true)?;
            finished.map_err(|e| keep.stopped(e))?;
        }
        // The codes last from now, not from when the build began (decision 0170).
        world.move_to(SystemClock.now()).await?;
        let (owner_code, claude_code) = org.hand_over().await?;
        for team in &built {
            team.shut_down();
        }
        Ok(Made {
            key: opened.key.clone(),
            owner_code,
            claude_code,
            owner_id: org.owner.id.clone(),
            reached_outside: keep.reached_before + world.outside.taken(),
            refused: players.iter().flat_map(|p| &p.refused).fold(
                std::collections::BTreeMap::new(),
                |mut all, why| {
                    *all.entry(why.clone()).or_default() += 1;
                    all
                },
            ),
        })
    }
    .await;
    world.stop().await;
    if result.is_ok() || !kept {
        let _ = std::fs::remove_dir_all(&folder);
    }
    result
}

/// The org being built: its signing key, its id, and for a new build, the Owner's code.
struct Opened {
    key: PublicKey,
    org_id: String,
    owner_code: Option<String>,
}

/// Makes the org in the empty install, or for a build that goes on, finds the one it began.
async fn open_org(
    args: &Args,
    config: &Config,
    store: &Store,
    saved: Option<&progress::Saved>,
    folder: &Path,
) -> anyhow::Result<Opened> {
    let orgs = store.served_orgs().await?;
    if let Some(saved) = saved {
        if !orgs.iter().any(|o| o.to_string() == saved.org_id) {
            bail!(
                "the install does not hold the org whose build {} began; clear the install and remove the folder to begin again",
                folder.display()
            );
        }
        return Ok(Opened {
            key: PublicKey::from_sec1(&saved.signing_key)?,
            org_id: saved.org_id.clone(),
            owner_code: None,
        });
    }
    if !orgs.is_empty() {
        bail!(
            "the install already has an org: fixtures are built into an empty install. A build that stopped before its teams were set up cannot go on: clear the install and remove {} to begin again",
            folder.display()
        );
    }
    // The master key is needed only to make the org; it goes out of scope with this function.
    let master = MasterKey::load(
        &config.master_key_file,
        &Passphrase::read(&config.master_key_passphrase_file)?,
    )?;
    let created = scribant_server::setup::create_org(
        store,
        &master,
        &args.host,
        &args.org_name,
        &args.owner_name,
    )
    .await?;
    Ok(Opened {
        key: created.signing_key.clone(),
        org_id: created.org.org.to_string(),
        owner_code: Some(created.owner_code.to_string()),
    })
}

/// The org and its teams: set up from the script for a new build, or opened again as saved,
/// with each team's progress and whether the history has all been played.
#[allow(
    clippy::too_many_arguments,
    reason = "what a new build and one that goes on each need"
)]
async fn set_up(
    world: &World,
    script: &plan::Script,
    args: &Args,
    teams: usize,
    start: OffsetDateTime,
    today: OffsetDateTime,
    saved: Option<progress::Saved>,
    owner_code: Option<String>,
) -> anyhow::Result<(
    team::Org,
    Vec<team::Team>,
    Option<Vec<progress::SavedPlayer>>,
    bool,
)> {
    if let Some(saved) = saved {
        eprintln!(
            "going on with the build from {}, as it was saved",
            saved.clock.date()
        );
        eprintln!("opening the devices again: each catches up with the server first");
        let org = team::Org::resume(world, &saved.org).await?;
        let mut built = Vec::new();
        for t in &saved.teams {
            built.push(team::Team::resume(world, script, &org, t).await?);
        }
        return Ok((org, built, Some(saved.players), saved.played));
    }
    let owner_code = owner_code.context("a new build has no Owner's code")?;
    let org = team::Org::build(
        world,
        script,
        &owner_code,
        &args.owner_name,
        &args.claude_name,
        start,
        today,
    )
    .await?;
    let namings = namings(script, teams, args.seed)?;
    let mut built = Vec::new();
    for (i, naming) in namings.into_iter().enumerate() {
        if teams > 1 {
            eprintln!("setting up team {} of {teams}: {}", i + 1, naming.product);
        }
        built.push(team::Team::build(world, script, &org, naming, today).await?);
    }
    Ok((org, built, None, false))
}

/// What every save of a build's progress holds, and where it goes: nowhere without `--state`.
struct Saver {
    folder: Option<PathBuf>,
    build: progress::Build,
    start: OffsetDateTime,
    today: OffsetDateTime,
    org_id: String,
    signing_key: Vec<u8>,
    /// Messages the customers' mail server took before this run.
    reached_before: usize,
    /// Where the history was ended short of `today`.
    ended: Option<OffsetDateTime>,
}

impl Saver {
    fn save(
        &self,
        world: &World,
        org: &team::Org,
        teams: &[team::Team],
        players: &[play::Player<'_>],
        played: bool,
    ) -> anyhow::Result<()> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        progress::Saved {
            build: self.build.clone(),
            start: self.start,
            today: self.today,
            clock: world.clock.now(),
            org_id: self.org_id.clone(),
            signing_key: self.signing_key.clone(),
            port: world.endpoint.port,
            devices: world.devices.load(Ordering::Relaxed),
            reached_outside: self.reached_before + world.outside.taken(),
            org: org.saved(),
            teams: teams.iter().map(team::Team::saved).collect(),
            players: players
                .iter()
                .map(play::Player::saved)
                .collect::<anyhow::Result<_>>()?,
            played,
            ended: self.ended,
        }
        .save(folder)
    }

    /// `error`, saying how to go on from it when the build's progress was kept.
    fn stopped(&self, error: anyhow::Error) -> anyhow::Error {
        match &self.folder {
            Some(folder) => error.context(format!(
                "the build stopped; its progress is saved in {}: run the same command again to go on",
                folder.display()
            )),
            None => error,
        }
    }
}

/// The timeline's scale and how many teams, from `--scale` and its options.
fn scale(args: &Args) -> anyhow::Result<(plan::Scale, usize)> {
    Ok(match args.scale.as_str() {
        "team" => (
            plan::Scale {
                days: 90,
                chat_per_day: 6,
                mail_per_day: 5,
                bugs_per_day: 1,
                support_per_day: 2,
                library_periods: 1,
            },
            1,
        ),
        "small" => (
            plan::Scale {
                days: 90,
                chat_per_day: 0,
                mail_per_day: 0,
                bugs_per_day: 0,
                support_per_day: 0,
                library_periods: 1,
            },
            1,
        ),
        "large" => {
            let days = args.days.unwrap_or(args.years * 365);
            if days < 7 || args.teams == 0 {
                bail!("--scale large needs at least one team and a week of history");
            }
            (
                plan::Scale {
                    days,
                    chat_per_day: 6,
                    mail_per_day: 5,
                    bugs_per_day: 1,
                    support_per_day: 2,
                    // Docs and Files once a quarter (decision 0167).
                    library_periods: usize::try_from(days / 90).unwrap_or(1).max(1),
                },
                args.teams,
            )
        }
        other => bail!("--scale is team, small or large, not {other:?}"),
    })
}

/// Each team's timeline, laid out from the seed and the team's number.
fn timelines(
    script: &plan::Script,
    teams: &[team::Team],
    span: plan::Span,
    scale: plan::Scale,
    seed: u64,
) -> Vec<Vec<plan::Timed>> {
    teams
        .iter()
        .zip(0u64..)
        .map(|(team, i)| {
            plan::lay_out(
                script,
                &team.members(),
                team.owner,
                team.claude,
                span,
                scale,
                seed.wrapping_add(i),
            )
        })
        .collect()
}

/// The teams' names: the script's own team first, then one for each product of the script's
/// large list, its people named from its first and last names, drawn by `seed` and never twice.
fn namings(script: &plan::Script, teams: usize, seed: u64) -> anyhow::Result<Vec<team::Naming>> {
    let large = &script.large;
    if teams > large.products.len() + 1 {
        bail!(
            "--teams is at most {}: the script names that many products",
            large.products.len() + 1
        );
    }
    let mut taken: std::collections::BTreeSet<String> =
        script.people.iter().map(|p| p.name.clone()).collect();
    let mut random = random::Random::new(seed ^ 0x7EA4_5000);
    let mut out = vec![team::Naming::script(script)];
    for product in large.products.iter().take(teams - 1) {
        let mut people = Vec::new();
        for _ in &script.people {
            let name = loop {
                let (Some(first), Some(last)) =
                    (random.pick(&large.first), random.pick(&large.last))
                else {
                    bail!("the script's large list has no names");
                };
                let name = format!("{first} {last}");
                if taken.insert(name.clone()) {
                    break name;
                }
            };
            people.push(name);
        }
        out.push(team::Naming::other(script, product, people));
    }
    Ok(out)
}

/// Plays every team's timeline at once, an hour of history at a time: each team plays its acts
/// in the hour, in order, and the teams wait for each other at its end, where the clock moves to
/// the hour's end and the jobs it makes due are settled (decision 0167). Progress is saved at
/// the start of each day, and when the build stops, by an error or Ctrl-C (decision 0170).
async fn play_side_by_side(
    world: &World,
    players: &mut [play::Player<'_>],
    timelines: &[Vec<plan::Timed>],
    save: &dyn Fn(&[play::Player<'_>]) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let total: usize = timelines.iter().map(Vec::len).sum();
    let mut shown = None;
    loop {
        let next = players
            .iter()
            .zip(timelines)
            .filter_map(|(p, t)| t.get(p.played()).map(|timed| timed.at))
            .min();
        let Some(next) = next else {
            return Ok(());
        };
        if shown != Some(next.date()) {
            if shown.is_some() {
                save(players)?;
            }
            shown = Some(next.date());
            let done: usize = players.iter().map(play::Player::played).sum();
            tracing::info!(done, total, at = %next, "playing the fixture");
            eprintln!("{done} of {total} changes, at {}", next.date());
        }
        let hour = next.replace_time(time::Time::from_hms(next.hour(), 0, 0)?);
        let until = hour + time::Duration::hours(1) - time::Duration::nanoseconds(1);
        // Every team plays its hour out, or stops at its act that failed, so that what each
        // has made is known when the build stops.
        let played = futures::future::join_all(
            players
                .iter_mut()
                .zip(timelines)
                .map(|(p, t)| p.play_until(t, until)),
        )
        .await;
        let failed = played.into_iter().find_map(Result::err);
        if let Some(error) = failed {
            save(players)?;
            return Err(error);
        }
        if world.stopping() {
            save(players)?;
            bail!("stopped by Ctrl-C");
        }
        if let Err(error) = world.move_to(until).await {
            save(players)?;
            return Err(error);
        }
    }
}

/// The server, on the fixture's clock, and how clients reach it.
pub(crate) struct World {
    server: Server,
    store: Store,
    clock: Arc<SetClock>,
    endpoint: Endpoint,
    /// The fixture's folder: its devices, and files made to upload.
    folder: PathBuf,
    /// The DNS and the customers' mail server, for mail from and to outside.
    outside: outside::Outside,
    /// Files made to upload, each in a folder of its own.
    made_files: AtomicUsize,
    /// Devices made, each with a folder of its own.
    devices: AtomicUsize,
    /// Whether the build is to stop between acts, as Ctrl-C asks.
    stopping: Arc<AtomicBool>,
}

impl World {
    /// Starts the server on `store`, listening on this machine alone, with a certificate of its
    /// own that only the fixture's clients trust. Its data goes where `config` says. A build
    /// that goes on from `resumed`, (port, devices made), listens where it did, with the same
    /// certificate, since its devices were enrolled there.
    async fn start(
        config: &Config,
        store: Store,
        clock: Arc<SetClock>,
        folder: &Path,
        host: &str,
        teams: usize,
        resumed: Option<(u16, usize)>,
    ) -> anyhow::Result<Self> {
        let host = host.to_ascii_lowercase();
        let (cert, key) = (folder.join("cert.pem"), folder.join("key.pem"));
        if resumed.is_none() {
            let made = rcgen::generate_simple_self_signed(vec![host.clone()])?;
            std::fs::write(&cert, made.cert.pem())?;
            std::fs::write(&key, made.signing_key.serialize_pem())?;
        }
        let cert_der =
            <rustls_pki_types::CertificateDer as rustls_pki_types::pem::PemObject>::pem_file_iter(
                &cert,
            )
            .context("the fixture's certificate")?
            .next()
            .context("the fixture's certificate is missing")??
            .to_vec();
        let (port, devices) = resumed.unwrap_or((0, 0));
        let mut config = config.clone();
        config.listen = SocketAddr::from(([127, 0, 0, 1], port));
        config.tls = Tls::Builtin { cert, key };
        // One team's devices need little of the server. Many teams' devices, all connected at
        // once, need what an instance has: a thread for each core, and job workers to match
        // (decision 0167).
        if teams == 1 {
            config.workers = 2;
            config.job_workers = 1;
        } else {
            config.workers = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
            config.job_workers = 4;
        }
        // The fixture's devices have no phones to wake, so its server sends no pushes.
        config.push.enabled = false;
        // Mail from and to outside stays on this machine: the gateway listens here alone, and
        // mail going out finds the customers' server through the fixture's own DNS.
        let outside = outside::Outside::start().await?;
        let clamav = config.smtp.as_ref().and_then(|s| s.clamav.clone());
        config.smtp = Some(scribant_server::config::SmtpConfig {
            listen: SocketAddr::from(([127, 0, 0, 1], 0)),
            hostname: outside::GATEWAY.to_owned(),
            clamav,
        });
        config.mail.nameservers = vec![outside.dns];
        config.mail.direct_port = outside.mx_port;
        config.mail.relay = None;
        let server = Server::start(&config, store.clone()).await?;
        let port = server.addr().port();
        Ok(Self {
            server,
            store,
            clock,
            endpoint: Endpoint {
                host,
                port,
                connect_to: Some(SocketAddr::from(([127, 0, 0, 1], port))),
                extra_roots: vec![cert_der],
            },
            folder: folder.to_path_buf(),
            outside,
            made_files: AtomicUsize::new(0),
            devices: AtomicUsize::new(devices),
            stopping: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Has Ctrl-C stop the build between acts, with its progress saved, rather than at once.
    fn stop_on_ctrl_c(&self) {
        let stopping = Arc::clone(&self.stopping);
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                eprintln!(
                    "stopping once the acts under way are done, to save the build's progress"
                );
                stopping.store(true, Ordering::Relaxed);
            }
        });
    }

    /// Whether the build is to stop between acts.
    pub(crate) fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    /// Where the fixture's devices keep their data and keys.
    pub(crate) fn devices(&self) -> PathBuf {
        self.folder.join("devices")
    }

    /// Where the server's SMTP gateway listens.
    pub(crate) fn smtp(&self) -> anyhow::Result<SocketAddr> {
        self.server
            .smtp_addr()
            .context("the server's SMTP gateway is not listening")
    }

    /// A number for a new device's folder, never given before.
    pub(crate) fn next_label(&self) -> usize {
        self.devices.fetch_add(1, Ordering::Relaxed)
    }

    /// Writes `bytes` to a new file called `name`, to upload.
    pub(crate) fn scratch_file(&self, name: &str, bytes: &[u8]) -> anyhow::Result<PathBuf> {
        let n = self.made_files.fetch_add(1, Ordering::Relaxed);
        let dir = self.folder.join("files").join(n.to_string());
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        Ok(path)
    }

    /// Moves the clock on to `at`, and waits for the jobs that makes due.
    pub(crate) async fn move_to(&self, at: OffsetDateTime) -> anyhow::Result<()> {
        if at > self.clock.now() {
            self.clock.set(at);
            self.settle_jobs().await?;
        }
        Ok(())
    }

    /// Waits until no job is due or running. That can take a while: the fixture's server runs
    /// one job worker, and an hour of history for many teams makes many jobs due. It fails only
    /// when the jobs stop moving, with nothing finished or queued for longer than a job may run.
    pub(crate) async fn settle_jobs(&self) -> anyhow::Result<()> {
        let mut seen = Vec::new();
        let mut deadline = tokio::time::Instant::now() + STALLED;
        loop {
            let left = self.store.jobs_due_or_running().await?;
            if left.is_empty() {
                return Ok(());
            }
            if left != seen {
                seen = left;
                deadline = tokio::time::Instant::now() + STALLED;
            } else if tokio::time::Instant::now() >= deadline {
                let kinds: Vec<String> =
                    seen.iter().map(|(kind, n)| format!("{n} {kind}")).collect();
                bail!(
                    "the server's jobs stopped moving for {} minutes, with these due or running: {}",
                    STALLED.as_secs() / 60,
                    kinds.join(", ")
                );
            }
            self.store.wake_jobs().await?;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn stop(self) {
        self.server.stop().await;
    }
}

/// Waits until `check` gives something, or fails after [`PATIENCE`].
pub(crate) async fn eventually<T, F, Fut>(what: &str, check: F) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = anyhow::Result<Option<T>>>,
{
    eventually_within(what, PATIENCE, check).await
}

/// Waits until `check` gives something, or fails after `patience`.
pub(crate) async fn eventually_within<T, F, Fut>(
    what: &str,
    patience: Duration,
    mut check: F,
) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = anyhow::Result<Option<T>>>,
{
    let deadline = tokio::time::Instant::now() + patience;
    loop {
        if let Some(value) = check().await? {
            return Ok(value);
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("timed out waiting for {what}");
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
