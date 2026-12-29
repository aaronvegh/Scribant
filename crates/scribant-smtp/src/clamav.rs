//! Malware scanning with ClamAV (spec 6.8, decisions 0093 and 0098). ClamAV runs in its own
//! container and is reached over its socket with clamd's `INSTREAM` command, so none of its
//! GPL-2.0 code is part of Scribant.
//!
//! `INSTREAM` sends the message in chunks, each with its length as four bytes, big-endian, and
//! ends with a zero length. clamd answers `stream: OK`, `stream: <name> FOUND`, or an error,
//! ended by a NUL since the command was sent as `zINSTREAM`.

use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// How much is sent in one chunk.
const CHUNK: usize = 64 * 1024;

/// The longest answer read.
const MAX_ANSWER: usize = 4096;

/// How long a scan may take, connecting included.
const TIMEOUT: Duration = Duration::from_mins(2);

/// Where clamd listens: `unix:/run/clamav/clamd.sock` or `tcp:clamav:3310`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClamdAddress {
    /// A Unix socket.
    Unix(PathBuf),
    /// A host and port.
    Tcp(String),
}

impl FromStr for ClamdAddress {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(path) = text.strip_prefix("unix:") {
            if path.starts_with('/') {
                return Ok(Self::Unix(PathBuf::from(path)));
            }
        } else if let Some(address) = text.strip_prefix("tcp:")
            && let Some((host, port)) = address.rsplit_once(':')
            && !host.is_empty()
            && port.parse::<u16>().is_ok()
        {
            return Ok(Self::Tcp(address.to_owned()));
        }
        Err(format!(
            "{text:?} is not clamd's address: give unix:/path/to/clamd.sock or tcp:host:port"
        ))
    }
}

/// What a scan found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    /// Nothing.
    Clean,
    /// Malware, by ClamAV's name for it.
    Found(String),
}

/// Why a scan could not be done: the message is then held, not delivered (decision 0098).
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// clamd could not be reached, or the connection failed.
    #[error("clamd could not be reached: {0}")]
    Io(#[from] std::io::Error),
    /// clamd took too long.
    #[error("clamd took too long")]
    TimedOut,
    /// clamd answered with an error, such as its size limit.
    #[error("clamd could not scan: {0}")]
    Refused(String),
}

/// A client of clamd.
#[derive(Debug, Clone)]
pub struct Clamd {
    address: ClamdAddress,
}

impl Clamd {
    /// A client of clamd at `address`.
    #[must_use]
    pub fn new(address: ClamdAddress) -> Self {
        Self { address }
    }

    /// Scans `content`.
    ///
    /// # Errors
    /// As [`ScanError`] says.
    pub async fn scan(&self, content: &[u8]) -> Result<Scan, ScanError> {
        tokio::time::timeout(TIMEOUT, async {
            match &self.address {
                ClamdAddress::Unix(path) => {
                    let stream = tokio::net::UnixStream::connect(path).await?;
                    instream(stream, content).await
                }
                ClamdAddress::Tcp(address) => {
                    let stream = tokio::net::TcpStream::connect(address).await?;
                    instream(stream, content).await
                }
            }
        })
        .await
        .map_err(|_| ScanError::TimedOut)?
    }
}

async fn instream<S>(mut stream: S, content: &[u8]) -> Result<Scan, ScanError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    stream.write_all(b"zINSTREAM\0").await?;
    for chunk in content.chunks(CHUNK) {
        let length = u32::try_from(chunk.len()).unwrap_or(u32::MAX);
        stream.write_all(&length.to_be_bytes()).await?;
        stream.write_all(chunk).await?;
    }
    stream.write_all(&[0, 0, 0, 0]).await?;
    stream.flush().await?;
    let mut answer = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if stream.read(&mut byte).await? == 0 || byte[0] == 0 {
            break;
        }
        answer.push(byte[0]);
        if answer.len() >= MAX_ANSWER {
            break;
        }
    }
    read_answer(&String::from_utf8_lossy(&answer))
}

fn read_answer(answer: &str) -> Result<Scan, ScanError> {
    let answer = answer.trim();
    let Some(result) = answer.strip_prefix("stream:").map(str::trim) else {
        return Err(ScanError::Refused(answer.to_owned()));
    };
    if result == "OK" {
        Ok(Scan::Clean)
    } else if let Some(name) = result.strip_suffix(" FOUND") {
        Ok(Scan::Found(name.trim().to_owned()))
    } else {
        Err(ScanError::Refused(result.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clamd that reads one `INSTREAM`, checks its framing, and answers `answer`; or `FOUND`
    /// if the content holds `MALWARE`.
    fn fake_clamd(path: &std::path::Path, answer: &'static str) {
        let listener = tokio::net::UnixListener::bind(path).unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut command = [0u8; 10];
            stream.read_exact(&mut command).await.unwrap();
            assert_eq!(&command, b"zINSTREAM\0");
            let mut content = Vec::new();
            loop {
                let mut length = [0u8; 4];
                stream.read_exact(&mut length).await.unwrap();
                let length = u32::from_be_bytes(length) as usize;
                if length == 0 {
                    break;
                }
                assert!(length <= CHUNK);
                let mut chunk = vec![0u8; length];
                stream.read_exact(&mut chunk).await.unwrap();
                content.extend(chunk);
            }
            let reply = if content.windows(7).any(|w| w == b"MALWARE") {
                "stream: Test.Malware FOUND"
            } else {
                answer
            };
            stream.write_all(reply.as_bytes()).await.unwrap();
            stream.write_all(b"\0").await.unwrap();
        });
    }

    fn socket(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("scribant-clamd-{}-{name}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[tokio::test]
    async fn clean_content_is_clean_and_sent_in_chunks() {
        let path = socket("clean");
        fake_clamd(&path, "stream: OK");
        let clamd = Clamd::new(ClamdAddress::Unix(path));
        let content = vec![b'x'; CHUNK * 2 + 10];
        assert_eq!(clamd.scan(&content).await.unwrap(), Scan::Clean);
    }

    #[tokio::test]
    async fn malware_is_found_by_name() {
        let path = socket("found");
        fake_clamd(&path, "stream: OK");
        let clamd = Clamd::new(ClamdAddress::Unix(path));
        assert_eq!(
            clamd.scan(b"some MALWARE here").await.unwrap(),
            Scan::Found("Test.Malware".into())
        );
    }

    #[tokio::test]
    async fn an_error_from_clamd_is_a_failure_to_scan() {
        let path = socket("limit");
        fake_clamd(&path, "INSTREAM size limit exceeded. ERROR");
        let clamd = Clamd::new(ClamdAddress::Unix(path));
        assert!(matches!(clamd.scan(b"x").await, Err(ScanError::Refused(_))));
    }

    #[tokio::test]
    async fn clamd_not_running_is_a_failure_to_scan() {
        let clamd = Clamd::new(ClamdAddress::Unix(socket("absent")));
        assert!(matches!(clamd.scan(b"x").await, Err(ScanError::Io(_))));
    }

    #[test]
    fn addresses_are_read_from_settings() {
        assert_eq!(
            "unix:/run/clamav/clamd.sock".parse(),
            Ok(ClamdAddress::Unix("/run/clamav/clamd.sock".into()))
        );
        assert_eq!(
            "tcp:clamav:3310".parse(),
            Ok(ClamdAddress::Tcp("clamav:3310".into()))
        );
        for bad in [
            "clamav:3310",
            "unix:relative.sock",
            "tcp:clamav",
            "tcp::3310",
            "tcp:h:99999",
        ] {
            assert!(bad.parse::<ClamdAddress>().is_err(), "{bad}");
        }
    }

    #[test]
    fn answers_are_read() {
        assert_eq!(read_answer("stream: OK").unwrap(), Scan::Clean);
        assert_eq!(
            read_answer("stream: Win.Test.EICAR_HDB-1 FOUND").unwrap(),
            Scan::Found("Win.Test.EICAR_HDB-1".into())
        );
        assert!(read_answer("UNKNOWN COMMAND").is_err());
    }
}
