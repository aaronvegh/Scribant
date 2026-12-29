//! `scribant-converter`: the preview converter's process (decision 0110).
//!
//!     scribant-converter serve      proves the sandbox, then serves on the socket
//!     scribant-converter end-jobs   run by the sandbox as the job user: ends every process
//!                                   the job user has
//!     scribant-converter convert KIND FILE OUT
//!                                   sends FILE to a running converter, for tests: the picture
//!                                   goes to OUT.png and any PDF to OUT.pdf
//!
//! Its settings come from the environment, with the container's defaults:
//! `SCRIBANT_CONVERTER_SOCKET` (`/run/scribant-converter/converter.sock`),
//! `SCRIBANT_CONVERTER_WORK` (`/work`), `SCRIBANT_CONVERTER_JOB_USER` (`10102:10102`) and
//! `SCRIBANT_CONVERTER_CLIENT_GID` (`10001`, the server's group).

use std::path::PathBuf;

use anyhow::{Context as _, bail};
use scribant_converter::service::{self, Connection};
use scribant_converter::{Kind, Reply, Request, Sandbox};
use tokio::io::AsyncReadExt as _;

fn setting(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

fn ids(text: &str) -> anyhow::Result<(u32, u32)> {
    let (uid, gid) = text.split_once(':').context("the job user is uid:gid")?;
    Ok((uid.parse()?, gid.parse()?))
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let socket = PathBuf::from(setting(
        "SCRIBANT_CONVERTER_SOCKET",
        "/run/scribant-converter/converter.sock",
    ));
    match args.first().map(String::as_str) {
        Some("serve") => runtime.block_on(serve(&socket)),
        Some("end-jobs") => end_jobs(),
        Some("convert") => {
            let [_, kind, file, out] = args.as_slice() else {
                bail!("usage: scribant-converter convert pdf|office|video FILE OUT");
            };
            runtime.block_on(convert(&socket, kind, file, out))
        }
        _ => bail!("usage: scribant-converter serve | convert KIND FILE OUT"),
    }
}

async fn serve(socket: &std::path::Path) -> anyhow::Result<()> {
    let (uid, gid) = ids(&setting("SCRIBANT_CONVERTER_JOB_USER", "10102:10102"))?;
    let client_gid: u32 = setting("SCRIBANT_CONVERTER_CLIENT_GID", "10001").parse()?;
    let sandbox = Sandbox {
        work: PathBuf::from(setting("SCRIBANT_CONVERTER_WORK", "/work")),
        scratch: vec![PathBuf::from("/tmp"), PathBuf::from("/dev/shm")],
        uid,
        gid,
        soffice: PathBuf::from("/usr/bin/soffice"),
        mutool: PathBuf::from("/usr/bin/mutool"),
        ffmpeg: PathBuf::from("/usr/bin/ffmpeg"),
        reaper: std::env::current_exe().context("the converter's own program")?,
    };
    service::check(&sandbox, std::path::Path::new("/bin/sleep"))
        .await
        .context("the converter is not sandboxed, and will not run")?;
    service::serve(&sandbox, socket, client_gid).await?;
    Ok(())
}

/// Every process this user may signal, killed. Run as the job user, that is every process of a
/// job; Linux never signals the caller itself or the first process this way.
fn end_jobs() -> anyhow::Result<()> {
    if nix::unistd::getuid().is_root() {
        bail!("end-jobs runs as the job user, never as root");
    }
    match nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(-1),
        nix::sys::signal::Signal::SIGKILL,
    ) {
        // No process to signal is a clean job.
        Ok(()) | Err(nix::errno::Errno::ESRCH) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

async fn convert(
    socket: &std::path::Path,
    kind: &str,
    file: &str,
    out: &str,
) -> anyhow::Result<()> {
    let kind = match kind {
        "pdf" => Kind::Pdf,
        "office" => Kind::Office,
        "video" => Kind::Video,
        other => bail!("no kind {other}"),
    };
    let mut bytes = Vec::new();
    tokio::fs::File::open(file)
        .await?
        .read_to_end(&mut bytes)
        .await?;
    let extension = std::path::Path::new(file)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin")
        .to_ascii_lowercase();
    let request = Request {
        kind,
        extension,
        size: bytes.len() as u64,
    };
    let mut connection = Connection::open(socket, &request).await?;
    connection.send(&bytes).await?;
    match connection.finish().await? {
        Reply::Made { picture, pdf, text } => {
            std::fs::write(format!("{out}.png"), picture)?;
            if !pdf.is_empty() {
                std::fs::write(format!("{out}.pdf"), pdf)?;
            }
            if !text.is_empty() {
                std::fs::write(format!("{out}.txt"), text)?;
            }
            Ok(())
        }
        Reply::NotMade(why) => bail!("not made: {why}"),
    }
}
