//! The converter's two ends of the socket: [`serve`], which runs in the converter's container,
//! and [`Connection`], which the server uses to send it a file.

use std::path::Path;
use std::time::Duration;

use tokio::io::AsyncWriteExt as _;
use tokio::net::{UnixListener, UnixStream};

use crate::protocol::{self, ProtocolError, Reply, Request};
use crate::sandbox::{Sandbox, SandboxError, check_no_network};

/// The longest the server waits for one file to be converted, sending included. Within a
/// job's four minutes (decision 0026).
pub const CONVERT_TIMEOUT: Duration = Duration::from_secs(180);

/// What went wrong serving.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// The sandbox is not what it must be: the converter stops rather than run unsafely.
    #[error(transparent)]
    Sandbox(#[from] SandboxError),
    /// The socket could not be set up.
    #[error("the socket: {0}")]
    Socket(std::io::Error),
}

/// Proves the sandbox before taking work: there is no network, and a process of the job user
/// does not outlive a clean.
///
/// # Errors
/// [`SandboxError::NotIsolated`] if either fails.
pub async fn check(sandbox: &Sandbox, sleep: &Path) -> Result<(), SandboxError> {
    check_no_network(Path::new("/sys/class/net"))?;
    let mut lingering = tokio::process::Command::new(sleep);
    lingering
        .arg("600")
        .env_clear()
        .uid(sandbox.uid)
        .gid(sandbox.gid)
        .process_group(0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = lingering.spawn()?;
    sandbox.clean().await?;
    if crate::sandbox::job_processes(Path::new("/proc"), sandbox.uid)?.is_empty() {
        let _ = child.wait().await;
        Ok(())
    } else {
        Err(SandboxError::NotIsolated(
            "a job process outlived the clean".into(),
        ))
    }
}

/// Serves on `socket` until the process is stopped, one file at a time. The socket is made
/// readable and writable by `client_gid`, the server's group, and nobody else.
///
/// # Errors
/// [`ServeError::Socket`] if the socket cannot be set up; [`ServeError::Sandbox`] if the
/// sandbox stops being one, as when a job's process outlives it.
pub async fn serve(sandbox: &Sandbox, socket: &Path, client_gid: u32) -> Result<(), ServeError> {
    match std::fs::remove_file(socket) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(ServeError::Socket(e)),
    }
    let listener = UnixListener::bind(socket).map_err(ServeError::Socket)?;
    std::os::unix::fs::chown(socket, None, Some(client_gid)).map_err(ServeError::Socket)?;
    std::fs::set_permissions(socket, std::os::unix::fs::PermissionsExt::from_mode(0o660))
        .map_err(ServeError::Socket)?;
    tracing::info!(socket = %socket.display(), "converter ready");
    loop {
        let (stream, _) = listener.accept().await.map_err(ServeError::Socket)?;
        match one(sandbox, stream).await {
            Ok(()) => {}
            Err(OneError::Sandbox(SandboxError::NotIsolated(why))) => {
                return Err(SandboxError::NotIsolated(why).into());
            }
            Err(error) => tracing::warn!(%error, "a conversion ended early"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum OneError {
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    #[error(transparent)]
    Sandbox(#[from] SandboxError),
}

async fn one(sandbox: &Sandbox, mut stream: UnixStream) -> Result<(), OneError> {
    let request = protocol::read_request(&mut stream).await?;
    let started = std::time::Instant::now();
    let reply = sandbox.convert(&request, &mut stream).await?;
    tracing::info!(
        kind = ?request.kind,
        size = request.size,
        made = matches!(reply, Reply::Made { .. }),
        ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "converted"
    );
    protocol::write_all(&mut stream, &reply.encode()?).await?;
    stream.shutdown().await.map_err(ProtocolError::Io)?;
    Ok(())
}

/// A file being sent to the converter, from the server.
#[derive(Debug)]
pub struct Connection {
    stream: UnixStream,
    left: u64,
}

impl Connection {
    /// Connects to the converter at `socket` and sends `request`; the file's bytes follow
    /// with [`Connection::send`].
    ///
    /// # Errors
    /// If the converter cannot be reached, or the request is not valid.
    pub async fn open(socket: &Path, request: &Request) -> Result<Self, ProtocolError> {
        let header = request.encode()?;
        let mut stream = UnixStream::connect(socket).await?;
        protocol::write_all(&mut stream, &header).await?;
        Ok(Self {
            stream,
            left: request.size,
        })
    }

    /// Sends the next bytes of the file.
    ///
    /// # Errors
    /// If the connection fails, or more is sent than the request said.
    pub async fn send(&mut self, bytes: &[u8]) -> Result<(), ProtocolError> {
        let n = bytes.len() as u64;
        if n > self.left {
            return Err(ProtocolError::Malformed("more than the request said"));
        }
        self.stream.write_all(bytes).await?;
        self.left -= n;
        Ok(())
    }

    /// Waits for the converter's reply, once the whole file is sent.
    ///
    /// # Errors
    /// If not all of the file was sent, or the reply is not valid.
    pub async fn finish(mut self) -> Result<Reply, ProtocolError> {
        if self.left != 0 {
            return Err(ProtocolError::Malformed("less than the request said"));
        }
        self.stream.flush().await?;
        protocol::read_reply(&mut self.stream).await
    }
}
