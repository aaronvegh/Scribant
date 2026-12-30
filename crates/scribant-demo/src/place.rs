//! What runs in a place's container: the place's server, while the desk has it run.
//!
//! The place waits until its settings appear, runs the server, and stops it once they are
//! gone. Then it ends, and Docker starts the container again, so that the next visitor's
//! server is run by a process the last one's never met.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::Context as _;
use tokio::process::{Child, Command};

use crate::making::{RUN, RUNNING, write};

/// How often the place looks whether its settings are there.
const LOOK: Duration = Duration::from_millis(300);

/// Runs the place in `folder` with the server's command, `server`, for one demo, or until
/// `stopping` is done.
///
/// # Errors
/// If the place's files cannot be used, or the server cannot be started.
pub async fn run(
    folder: &Path,
    server: &Path,
    stopping: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let run = folder.join("config").join(RUN);
    let running = folder.join("data").join(RUNNING);
    // Left by a place that was cut off: nothing runs yet.
    let _ = std::fs::remove_file(&running);
    tokio::pin!(stopping);
    let result = tokio::select! {
        result = serve(&run, &running, server) => result,
        () = &mut stopping => Ok(()),
    };
    let _ = std::fs::remove_file(&running);
    result
}

async fn serve(run: &Path, running: &Path, server: &Path) -> anyhow::Result<()> {
    while !run.exists() {
        tokio::time::sleep(LOOK).await;
    }
    write(running, b"")?;
    let mut child = start(server, run)?;
    tracing::info!("the demo's server is started");
    while run.exists() {
        tokio::select! {
            ended = child.wait() => {
                tracing::warn!(status = ?ended?, "the demo's server ended; starting it again");
                tokio::time::sleep(Duration::from_secs(1)).await;
                if run.exists() {
                    child = start(server, run)?;
                }
            }
            () = tokio::time::sleep(LOOK) => {}
        }
    }
    // Everything it holds is about to be deleted: it need not finish anything.
    let _ = child.kill().await;
    tracing::info!("the demo is over");
    Ok(())
}

fn start(server: &Path, settings: &Path) -> anyhow::Result<Child> {
    Command::new(server)
        .arg("--config")
        .arg(settings)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("starting {}", server.display()))
}
