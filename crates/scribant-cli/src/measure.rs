//! `scribant measure`: how long each screen's live query takes on this device's data (spec 9.4;
//! Phase 4's stabilisation, step 2). A change to any object wakes every live query that shows
//! objects, so the sum of those is what one message arriving costs a device with every app open.

use std::time::{Duration, Instant};

use scribant_client_core::Account;
use scribant_client_core::browser::DocsPlace;
use scribant_client_core::issues::IssueFilter;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::MailFolder;

use anyhow::bail;
use scribant_client_core::view::ConnectionView;

use crate::device::{self, Device, DeviceArgs};

/// The window a conversation opens with in the Mac app.
const WINDOW: u32 = 50;

/// `scribant measure`: a first sync with `sync`, otherwise the screens' timings. The client
/// core's warnings, and more with `RUST_LOG`, go to standard error.
pub(crate) async fn measure(args: &DeviceArgs, rounds: usize, sync: bool) -> anyhow::Result<()> {
    let _telemetry = scribant_server::telemetry::init(
        &std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".to_owned()),
        None,
    )?;
    if sync {
        self::sync(args).await
    } else {
        run(args, rounds).await
    }
}

/// Times each screen's query `rounds` times, and prints the median, the slowest and the size of
/// its result.
async fn run(args: &DeviceArgs, rounds: usize) -> anyhow::Result<()> {
    let device = Device::open(args)?;
    let account = device.account().await?;
    // Caught up first, so that what arrives does not run beside the timings. Without the
    // server, what the device holds is measured as it is.
    if let Err(error) = device::live(&account).await {
        eprintln!("measuring what this device holds, offline: {error:#}");
    } else {
        let _ = device::settled(&account).await;
    }
    held(&account).await?;
    println!();
    let queries = screens(&account).await?;
    println!(
        "{:<34} {:>9} {:>9} {:>10}",
        "query", "median ms", "max ms", "result KB"
    );
    let mut woken = Duration::ZERO;
    for (name, query) in queries {
        let wakes = !matches!(query, LiveQuery::Directory);
        let mut times = Vec::with_capacity(rounds);
        let mut size = 0;
        for _ in 0..rounds.max(1) {
            let started = Instant::now();
            let result = account.read(query.clone()).await?;
            times.push(started.elapsed());
            size = serde_json::to_vec(&result)?.len();
        }
        times.sort();
        let median = times[times.len() / 2];
        let slowest = times[times.len() - 1];
        if wakes {
            woken += median;
        }
        println!(
            "{name:<34} {:>9.1} {:>9.1} {:>10.1}",
            ms(median),
            ms(slowest),
            kb(size)
        );
    }
    println!(
        "\nOne change to any object wakes each query above but the directory: {:.1} ms together.",
        ms(woken)
    );
    Ok(())
}

/// How long a reconnect may take before measuring gives up: a snapshot of a large org.
const SYNC_PATIENCE: Duration = Duration::from_mins(10);

/// Times one reconnect (Phase 4's stabilisation, step 3): from opening the device, which signs
/// in from the cursor it stored, to live. Prints whether the server sent a snapshot, and how
/// many objects it held, or only the events since the cursor.
async fn sync(args: &DeviceArgs) -> anyhow::Result<()> {
    let started = Instant::now();
    let device = Device::open(args)?;
    let account = device.account().await?;
    let mut signed_in = None;
    let mut snapshot: Option<u64> = None;
    loop {
        let view = account.view().await?;
        if let Some(getting) = view.getting {
            let seen = getting.total.unwrap_or(getting.received);
            snapshot = Some(snapshot.map_or(seen, |s| s.max(seen)));
        }
        match view.connection {
            ConnectionView::Live => break,
            ConnectionView::CatchingUp if signed_in.is_none() => {
                signed_in = Some(started.elapsed());
            }
            ConnectionView::OrgKeyMismatch | ConnectionView::SignInRefused { .. } => {
                bail!("{} refused this device", view.host)
            }
            _ if started.elapsed() > SYNC_PATIENCE => bail!("not live after {SYNC_PATIENCE:?}"),
            _ => {}
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let live = started.elapsed();
    println!("signed in      {:>9.1} ms", ms(signed_in.unwrap_or(live)));
    println!("live           {:>9.1} ms", ms(live));
    match snapshot {
        Some(objects) => println!("sent           a snapshot of {objects} objects"),
        None => println!("sent           the events since the cursor, or a snapshot in one part"),
    }
    held(&account).await
}

/// What the device holds: the file, its scopes, and its objects and annotations by type.
async fn held(account: &Account) -> anyhow::Result<()> {
    let h = account.holdings().await?;
    println!(
        "\nholds          {:.1} MB in its file, {:.1} MB of it free",
        mb(h.file_bytes),
        mb(h.free_bytes)
    );
    println!(
        "scopes         {} containers, {} single objects{}",
        h.containers,
        h.single_objects,
        if h.own { ", and its own marks" } else { "" }
    );
    for (what, rows) in [
        ("objects", &h.objects),
        ("annotations", &h.annotations),
        ("tables", &h.tables),
    ] {
        let count: u64 = rows.iter().map(|r| r.count).sum();
        let bytes: u64 = rows.iter().map(|r| r.bytes).sum();
        println!("{what:<14} {count} taking {:.1} MB", mb(bytes));
        for row in rows.iter().take(8) {
            println!(
                "  {:<32} {:>8} {:>9.1} MB",
                row.name,
                row.count,
                mb(row.bytes)
            );
        }
    }
    Ok(())
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a size shown to a tenth of a MB"
)]
fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a size shown to a tenth of a KB"
)]
fn kb(bytes: usize) -> f64 {
    bytes as f64 / 1024.0
}

/// The queries each app's main screen watches, on the first of what it lists: Chat's list, a
/// channel and a direct conversation and a thread in it, Saved; Home; Mail's navigation, the
/// first mailbox's inbox and a conversation in it; Issues' navigation, every list's issues and
/// one; Docs' navigation, Recent and the first space; and the notifications.
async fn screens(account: &Account) -> anyhow::Result<Vec<(String, LiveQuery)>> {
    let mut queries: Vec<(String, LiveQuery)> = vec![
        ("directory".into(), LiveQuery::Directory),
        ("chat: list".into(), LiveQuery::Conversations),
        ("chat: saved".into(), LiveQuery::Saved),
        ("home".into(), LiveQuery::Home),
        ("notifications".into(), LiveQuery::Notifications),
        ("mail: navigation".into(), LiveQuery::MailNavigation),
        ("mail: drafts".into(), LiveQuery::MailDrafts),
        ("issues: navigation".into(), LiveQuery::IssuesNavigation),
        (
            "issues: every list".into(),
            LiveQuery::IssueList {
                list: None,
                filter: IssueFilter::default(),
            },
        ),
        ("docs: navigation".into(), LiveQuery::DocsNavigation),
        (
            "docs: recent".into(),
            LiveQuery::DocsListing {
                place: DocsPlace::Recent,
            },
        ),
    ];

    chat(account, &mut queries).await?;
    others(account, &mut queries).await?;
    queries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(queries)
}

/// Chat's busiest channel, its first direct conversation, each with its pins, and a thread.
async fn chat(account: &Account, queries: &mut Vec<(String, LiveQuery)>) -> anyhow::Result<()> {
    if let LiveResult::Conversations(list) = account.read(LiveQuery::Conversations).await? {
        let channel = list
            .spaces
            .iter()
            .flat_map(|s| &s.channels)
            .max_by_key(|c| c.last_message_at.clone());
        let direct = list
            .starred
            .iter()
            .chain(&list.direct)
            .find(|c| c.kind == "direct");
        for (what, entry) in [("channel", channel), ("direct", direct)] {
            let Some(entry) = entry else { continue };
            let conversation = LiveQuery::Conversation {
                conversation: entry.id.clone(),
                newest: Some(WINDOW),
                through: None,
            };
            if what == "channel"
                && let LiveResult::Conversation(view) = account.read(conversation.clone()).await?
                && let Some(root) = view.messages.iter().rev().find(|m| m.replies > 0)
            {
                queries.push((
                    "chat: thread".into(),
                    LiveQuery::Thread {
                        message: root.id.clone(),
                    },
                ));
            }
            queries.push((format!("chat: {what}, newest {WINDOW}"), conversation));
            queries.push((
                format!("chat: {what}'s pins"),
                LiveQuery::Pins {
                    conversation: entry.id.clone(),
                },
            ));
        }
    }
    Ok(())
}

/// Mail's first inbox and a conversation in it, Issues' first list and an issue in it, and
/// Docs' first space.
async fn others(account: &Account, queries: &mut Vec<(String, LiveQuery)>) -> anyhow::Result<()> {
    if let LiveResult::MailNavigation(nav) = account.read(LiveQuery::MailNavigation).await?
        && let Some(mailbox) = nav.mailboxes.first()
    {
        let inbox = LiveQuery::MailList {
            mailbox: mailbox.id.clone(),
            folder: MailFolder::Inbox,
        };
        if let LiveResult::MailList(list) = account.read(inbox.clone()).await?
            && let Some(row) = list.rows.first()
        {
            queries.push((
                "mail: a conversation".into(),
                LiveQuery::MailConversation {
                    conversation: row.conversation.clone(),
                },
            ));
        }
        queries.push(("mail: inbox".into(), inbox));
    }

    if let LiveResult::IssuesNavigation(nav) = account.read(LiveQuery::IssuesNavigation).await?
        && let Some(list) = nav.lists.first()
    {
        let issues = LiveQuery::IssueList {
            list: Some(list.id.clone()),
            filter: IssueFilter::default(),
        };
        if let LiveResult::IssueList(found) = account.read(issues.clone()).await?
            && let Some(issue) = found.issues.first()
        {
            queries.push((
                "issues: an issue".into(),
                LiveQuery::Issue {
                    issue: issue.id.clone(),
                },
            ));
        }
        queries.push(("issues: a list".into(), issues));
    }

    if let LiveResult::DocsNavigation(nav) = account.read(LiveQuery::DocsNavigation).await?
        && let Some(space) = nav.spaces.first()
    {
        queries.push((
            "docs: a space".into(),
            LiveQuery::DocsListing {
                place: DocsPlace::Folder {
                    id: space.id.clone(),
                },
            },
        ));
    }
    Ok(())
}
