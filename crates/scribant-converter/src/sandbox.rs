//! Converting one file, in a sandbox (decision 0110).
//!
//! The converter's container has no network, a read-only root, and nothing of the server's: no
//! database, no keys, no other files. Inside it, each file is converted by tools running as a
//! user of their own, the job user, in a folder of their own. Before a job starts and after it
//! ends, every process of the job user is killed and the folder is removed, and jobs run one
//! at a time. So a file that takes over a tool finds nothing of any other file, and leaves
//! nothing behind for the next, which may be another org's.
//!
//! The tools' output is read only once every job process is dead, and only as plain files, never
//! through a link, so a tool cannot point the converter at anything else in the container.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::Command;

use crate::protocol::{Kind, MAX_PDF, MAX_PICTURE, MAX_TEXT, Reply, Request};

/// The longest LibreOffice may take to make a PDF of one file.
const OFFICE_TIMEOUT: Duration = Duration::from_secs(120);
/// The longest MuPDF may take to draw a page, or FFmpeg to find a frame. With LibreOffice's,
/// within the server's wait for a file (`service::CONVERT_TIMEOUT`).
const DRAW_TIMEOUT: Duration = Duration::from_secs(30);

/// The longer side of the picture, in pixels. The server makes its thumbnail from it.
const PICTURE_EDGE: u32 = 1024;

/// What went wrong running a job: the converter itself, not the file.
#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    /// The container is not the sandbox it must be.
    #[error("not isolated: {0}")]
    NotIsolated(String),
    /// The connection ended before the whole file arrived.
    #[error("the file was cut short")]
    CutShort,
    /// Reading, writing or running failed.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// Where tools are, and who and where they run as.
#[derive(Debug, Clone)]
pub struct Sandbox {
    /// The folder jobs run in, owned by the converter; each job has a folder inside it.
    pub work: PathBuf,
    /// Folders anyone may write to, emptied with the job's folder: the container's `/tmp`, a
    /// tmpfs where LibreOffice keeps its pipe whatever it is told, and `/dev/shm`.
    pub scratch: Vec<PathBuf>,
    /// The job user's id.
    pub uid: u32,
    /// The job user's group.
    pub gid: u32,
    /// LibreOffice.
    pub soffice: PathBuf,
    /// MuPDF's `mutool`.
    pub mutool: PathBuf,
    /// FFmpeg.
    pub ffmpeg: PathBuf,
    /// The converter's own program, run as the job user with `end-jobs` to end every process
    /// the job user has.
    pub reaper: PathBuf,
}

/// Refuses to run anywhere that has a network: no interface but loopback may be up. `net` is
/// `/sys/class/net`. The kernel may give even a namespace with no network its fallback tunnel
/// devices, such as `tunl0`, but they are down, with no address, and raising one needs
/// `CAP_NET_ADMIN`, which the converter never has.
///
/// # Errors
/// [`SandboxError::NotIsolated`] if another interface is up, or the interfaces cannot be read.
pub fn check_no_network(net: &Path) -> Result<(), SandboxError> {
    let entries = std::fs::read_dir(net)
        .map_err(|e| SandboxError::NotIsolated(format!("cannot list network interfaces: {e}")))?;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        // Not every entry is an interface: `bonding_masters` is a setting. An interface has
        // an index.
        if name == "lo" || !entry.path().join("ifindex").exists() {
            continue;
        }
        let flags = std::fs::read_to_string(entry.path().join("flags"))
            .ok()
            .and_then(|f| u32::from_str_radix(f.trim().trim_start_matches("0x"), 16).ok());
        // IFF_UP; an interface whose flags cannot be read counts as up.
        if flags.is_none_or(|f| f & 0x1 != 0) {
            return Err(SandboxError::NotIsolated(format!(
                "a network interface, {}, is up: run the converter with no network",
                name.to_string_lossy()
            )));
        }
    }
    Ok(())
}

/// The processes of `uid` still running, from `/proc`. A zombie has ended and holds nothing,
/// so it does not count; `tini`, the container's first process, reaps it.
///
/// # Errors
/// If `/proc` cannot be read.
pub fn job_processes(proc: &Path, uid: u32) -> Result<Vec<u32>, SandboxError> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(proc)? {
        let entry = entry?;
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        // A process that has just ended has no status any more.
        let Ok(status) = std::fs::read_to_string(entry.path().join("status")) else {
            continue;
        };
        let zombie = status
            .lines()
            .find_map(|l| l.strip_prefix("State:"))
            .is_some_and(|state| state.trim_start().starts_with('Z'));
        if zombie {
            continue;
        }
        let real = status
            .lines()
            .find_map(|l| l.strip_prefix("Uid:"))
            .and_then(|ids| ids.split_whitespace().next())
            .and_then(|id| id.parse::<u32>().ok());
        if real == Some(uid) {
            found.push(pid);
        }
    }
    Ok(found)
}

impl Sandbox {
    fn job_dir(&self) -> PathBuf {
        self.work.join("job")
    }

    /// A tool, run as the job user in the job's folder, with nothing of the converter's
    /// environment.
    fn tool(&self, program: &Path) -> Command {
        let dir = self.job_dir();
        let mut command = Command::new(program);
        command
            .current_dir(&dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &dir)
            .env("TMPDIR", &dir)
            .env("LANG", "C.UTF-8")
            .uid(self.uid)
            .gid(self.gid)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }

    /// Runs a tool to its end, or kills it at the time limit. Returns whether it succeeded and
    /// the start of what it said, for the log.
    async fn run(
        &self,
        mut command: Command,
        limit: Duration,
    ) -> Result<(bool, String), SandboxError> {
        let mut child = command.spawn()?;
        let mut stderr = child.stderr.take();
        let said = async {
            let mut said = Vec::new();
            if let Some(stderr) = stderr.as_mut() {
                let _ = stderr.take(4096).read_to_end(&mut said).await;
                // The rest is read and dropped, so a tool that says much is not stalled on it.
                let _ = tokio::io::copy(stderr, &mut tokio::io::sink()).await;
            }
            String::from_utf8_lossy(&said).into_owned()
        };
        let waited = tokio::time::timeout(limit, async { tokio::join!(child.wait(), said) }).await;
        if let Ok((status, said)) = waited {
            Ok((status?.success(), said))
        } else {
            let _ = child.start_kill();
            Ok((false, "timed out".into()))
        }
    }

    /// Ends every process of the job user and removes the job's folder. Run before and after
    /// every job.
    ///
    /// # Errors
    /// If a process of the job user is still running afterwards, or the folder cannot be
    /// removed. The scratch folders are emptied too.
    pub async fn clean(&self) -> Result<(), SandboxError> {
        self.clean_processes().await?;
        match tokio::fs::remove_dir_all(self.job_dir()).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        for dir in &self.scratch {
            empty(dir).await?;
        }
        Ok(())
    }
}

/// Removes everything in `dir`, leaving it.
async fn empty(dir: &Path) -> Result<(), SandboxError> {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    while let Some(entry) = entries.next_entry().await? {
        // Never through a link: only the link goes.
        if entry.file_type().await?.is_dir() {
            tokio::fs::remove_dir_all(entry.path()).await?;
        } else {
            tokio::fs::remove_file(entry.path()).await?;
        }
    }
    Ok(())
}

impl Sandbox {
    /// Converts the file that follows `request` on `input`. The answer is [`Reply::NotMade`]
    /// when the file is the trouble; an error is the converter's own.
    ///
    /// # Errors
    /// If the file is cut short, or the sandbox cannot be set up or cleaned.
    pub async fn convert(
        &self,
        request: &Request,
        input: &mut (impl AsyncRead + Unpin),
    ) -> Result<Reply, SandboxError> {
        self.clean().await?;
        let dir = self.job_dir();
        tokio::fs::create_dir(&dir).await?;
        std::os::unix::fs::chown(&dir, Some(self.uid), Some(self.gid))?;
        tokio::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .await?;
        let name = format!("input.{}", request.extension);
        let path = dir.join(&name);
        {
            let mut file = tokio::fs::File::create(&path).await?;
            let copied = tokio::io::copy(&mut input.take(request.size), &mut file).await?;
            if copied != request.size {
                self.clean().await?;
                return Err(SandboxError::CutShort);
            }
            file.flush().await?;
        }
        std::os::unix::fs::chown(&path, Some(self.uid), Some(self.gid))?;
        let made = self.run_tools(request.kind, &name).await;
        // Nothing of the job may still run while its output is read.
        let killed = self.clean_processes().await;
        let reply = match (made, killed) {
            (Ok(Some(pdf_name)), Ok(())) => self.collect(&pdf_name),
            (Ok(None), Ok(())) => Ok(Reply::NotMade("the tools could not open the file".into())),
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        self.clean().await?;
        reply
    }

    /// Ends every job process, leaving the folder to be read.
    async fn clean_processes(&self) -> Result<(), SandboxError> {
        for _ in 0..20 {
            if job_processes(Path::new("/proc"), self.uid)?.is_empty() {
                return Ok(());
            }
            // `end-jobs`, as the job user, kills every process the job user may signal: its
            // own, and nothing else.
            let _ = Command::new(&self.reaper)
                .arg("end-jobs")
                .env_clear()
                .uid(self.uid)
                .gid(self.gid)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Err(SandboxError::NotIsolated(
            "job processes outlived their job".into(),
        ))
    }

    /// Runs the tools for `kind` on the input. Returns the PDF to keep, as a path in the job's
    /// folder ("" for none), once the picture is made; `None` if it was not.
    async fn run_tools(&self, kind: Kind, input: &str) -> Result<Option<String>, SandboxError> {
        let edge = PICTURE_EDGE.to_string();
        let profile = format!(
            "-env:UserInstallation=file://{}/profile",
            self.job_dir().display()
        );
        let (pdf, keep) = match kind {
            Kind::Pdf => (input.to_owned(), String::new()),
            Kind::Office => {
                let mut office = self.tool(&self.soffice);
                office.args([
                    "--headless",
                    "--norestore",
                    "--nologo",
                    "--nolockcheck",
                    "--nodefault",
                    &profile,
                    "--convert-to",
                    "pdf",
                    "--outdir",
                    "out",
                    input,
                ]);
                let (ok, said) = self.run(office, OFFICE_TIMEOUT).await?;
                if !ok {
                    tracing::info!(said = %said.trim(), "LibreOffice could not convert the file");
                    return Ok(None);
                }
                let stem = input.split('.').next().unwrap_or("input");
                let made = format!("out/{stem}.pdf");
                (made.clone(), made)
            }
            Kind::Video => {
                for at in ["1", "0"] {
                    let mut ffmpeg = self.tool(&self.ffmpeg);
                    ffmpeg.args([
                        "-nostdin",
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-protocol_whitelist",
                        "file",
                        "-ss",
                        at,
                        "-i",
                        input,
                        "-frames:v",
                        "1",
                        "-vf",
                        &format!("scale='min({edge},iw)':'min({edge},ih)':force_original_aspect_ratio=decrease"),
                        "-f",
                        "image2",
                        "-c:v",
                        "png",
                        "-y",
                        "page.png",
                    ]);
                    let (ok, said) = self.run(ffmpeg, DRAW_TIMEOUT).await?;
                    if ok && tokio::fs::try_exists(self.job_dir().join("page.png")).await? {
                        return Ok(Some(String::new()));
                    }
                    tracing::info!(said = %said.trim(), at, "FFmpeg found no frame");
                }
                return Ok(None);
            }
        };
        let mut draw = self.tool(&self.mutool);
        draw.args([
            "draw", "-q", "-F", "png", "-o", "page.png", "-w", &edge, "-h", &edge, "-r", "150",
            &pdf, "1",
        ]);
        let (ok, said) = self.run(draw, DRAW_TIMEOUT).await?;
        if !ok {
            tracing::info!(said = %said.trim(), "MuPDF could not draw the first page");
            return Ok(None);
        }
        // The text of every page, to search by (decision 0114). A file whose text cannot be
        // read still has its picture.
        let mut text = self.tool(&self.mutool);
        text.args(["draw", "-q", "-F", "txt", "-o", "text.txt", &pdf]);
        let (ok, said) = self.run(text, DRAW_TIMEOUT).await?;
        if !ok {
            tracing::info!(said = %said.trim(), "MuPDF could not read the text");
        }
        Ok(Some(keep))
    }

    /// Reads the job's output: `page.png`; the PDF at `pdf` if it is not empty; and the start of
    /// `text.txt`, if there is one. Each must be a plain file, reached through plain folders,
    /// and the picture and PDF within their limits.
    fn collect(&self, pdf: &str) -> Result<Reply, SandboxError> {
        let dir = self.job_dir();
        let Some(picture) = read_plain(&dir, "page.png", u64::from(MAX_PICTURE))? else {
            return Ok(Reply::NotMade("no picture was made".into()));
        };
        let pdf = if pdf.is_empty() {
            Vec::new()
        } else {
            match read_plain(&dir, pdf, MAX_PDF)? {
                Some(pdf) => pdf,
                None => return Ok(Reply::NotMade("no PDF was made".into())),
            }
        };
        let text = read_start(&dir, "text.txt", u64::from(MAX_TEXT))?
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        Ok(Reply::Made { picture, pdf, text })
    }
}

/// The file at `relative` under `dir`, if every step to it is a plain folder and it is a plain
/// file of at most `limit` bytes. Only read once nothing of the job runs, so nothing changes
/// between the checks and the read.
fn read_plain(dir: &Path, relative: &str, limit: u64) -> Result<Option<Vec<u8>>, SandboxError> {
    match plain_file(dir, relative) {
        Some((path, len)) if len <= limit => Ok(Some(std::fs::read(&path)?)),
        _ => Ok(None),
    }
}

/// At most the first `most` bytes of the file at `relative` under `dir`, if it is a plain file
/// reached through plain folders, as [`read_plain`] reads it.
fn read_start(dir: &Path, relative: &str, most: u64) -> Result<Option<Vec<u8>>, SandboxError> {
    let Some((path, _)) = plain_file(dir, relative) else {
        return Ok(None);
    };
    let mut start = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(std::fs::File::open(&path)?, most),
        &mut start,
    )?;
    Ok(Some(start))
}

/// The path and size of the file at `relative` under `dir`, if every step to it is a plain
/// folder and it is a plain file.
fn plain_file(dir: &Path, relative: &str) -> Option<(PathBuf, u64)> {
    let mut path = dir.to_path_buf();
    let parts: Vec<&str> = relative.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        path.push(part);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            return None;
        };
        let last = i + 1 == parts.len();
        let plain = if last {
            meta.file_type().is_file()
        } else {
            meta.file_type().is_dir()
        };
        if !plain {
            return None;
        }
        if last {
            return Some((path, meta.len()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "scribant-converter-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_loopback_counts_as_no_network() {
        let net = temp();
        std::fs::create_dir(net.join("lo")).unwrap();
        std::fs::write(net.join("lo/ifindex"), "1").unwrap();
        std::fs::write(net.join("bonding_masters"), "").unwrap();
        check_no_network(&net).unwrap();
        std::fs::create_dir(net.join("tunl0")).unwrap();
        std::fs::write(net.join("tunl0/ifindex"), "2").unwrap();
        std::fs::write(net.join("tunl0/flags"), "0x80\n").unwrap();
        check_no_network(&net).unwrap();
        std::fs::create_dir(net.join("eth0")).unwrap();
        std::fs::write(net.join("eth0/ifindex"), "3").unwrap();
        assert!(check_no_network(&net).is_err(), "flags unread count as up");
        std::fs::write(net.join("eth0/flags"), "0x1003\n").unwrap();
        assert!(matches!(
            check_no_network(&net),
            Err(SandboxError::NotIsolated(_))
        ));
        assert!(check_no_network(&net.join("missing")).is_err());
    }

    #[test]
    fn text_is_read_from_its_start_and_never_through_a_link() {
        let dir = temp();
        std::fs::write(dir.join("text.txt"), b"first words, then more").unwrap();
        assert_eq!(
            read_start(&dir, "text.txt", 11).unwrap().unwrap(),
            b"first words"
        );
        assert!(read_start(&dir, "missing.txt", 11).unwrap().is_none());
        std::fs::write(dir.join("secret"), b"not the job's").unwrap();
        std::fs::remove_file(dir.join("text.txt")).unwrap();
        std::os::unix::fs::symlink(dir.join("secret"), dir.join("text.txt")).unwrap();
        assert!(read_start(&dir, "text.txt", 100).unwrap().is_none());
    }

    #[test]
    fn output_is_read_only_as_plain_files_within_their_limit() {
        let dir = temp();
        std::fs::create_dir(dir.join("out")).unwrap();
        std::fs::write(dir.join("page.png"), b"png").unwrap();
        std::fs::write(dir.join("out/input.pdf"), b"pdf").unwrap();
        std::fs::write(dir.join("secret"), b"not the job's").unwrap();
        assert_eq!(read_plain(&dir, "page.png", 10).unwrap().unwrap(), b"png");
        assert_eq!(
            read_plain(&dir, "out/input.pdf", 10).unwrap().unwrap(),
            b"pdf"
        );
        assert!(
            read_plain(&dir, "page.png", 2).unwrap().is_none(),
            "over its limit"
        );
        assert!(read_plain(&dir, "missing.png", 10).unwrap().is_none());
        // A link, to a file or through a folder, is never followed.
        std::fs::remove_file(dir.join("page.png")).unwrap();
        std::os::unix::fs::symlink(dir.join("secret"), dir.join("page.png")).unwrap();
        assert!(read_plain(&dir, "page.png", 100).unwrap().is_none());
        let elsewhere = temp();
        std::fs::write(elsewhere.join("input.pdf"), b"elsewhere").unwrap();
        std::fs::remove_dir_all(dir.join("out")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.join("out")).unwrap();
        assert!(read_plain(&dir, "out/input.pdf", 100).unwrap().is_none());
    }
}
