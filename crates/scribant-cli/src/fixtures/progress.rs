//! Where a build of the fixture got to, kept in its folder so that a build that stopped goes
//! on from there when run again (decision 0170).
//!
//! The server keeps what the org holds; this keeps what the fixture knows that the server does
//! not: which device is whose, what each act made, and how far each team has played. It is
//! saved once the teams are set up, at the start of each day of history, and when the build
//! stops, by an error or by Ctrl-C.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// The file in the fixture's folder.
const FILE: &str = "progress.json";

/// What a build is building, which a build that goes on must build too.
#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub(super) struct Build {
    pub(super) host: String,
    pub(super) org_name: String,
    pub(super) owner_name: String,
    pub(super) claude_name: String,
    pub(super) scale: String,
    pub(super) teams: usize,
    pub(super) days: i64,
    pub(super) utc_offset: i8,
    pub(super) seed: u64,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Saved {
    pub(super) build: Build,
    /// When the history starts and ends: the end was today when the build began.
    #[serde(with = "time::serde::rfc3339")]
    pub(super) start: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(super) today: OffsetDateTime,
    /// The fixture's clock when this was saved.
    #[serde(with = "time::serde::rfc3339")]
    pub(super) clock: OffsetDateTime,
    pub(super) org_id: String,
    /// The org's signing key, as its SEC1 bytes.
    pub(super) signing_key: Vec<u8>,
    /// The port the fixture's server listens on, which its devices were enrolled with.
    pub(super) port: u16,
    /// Devices made so far, which numbers each new one's folder.
    pub(super) devices: usize,
    /// Messages the customers' mail server has taken so far.
    pub(super) reached_outside: usize,
    pub(super) org: SavedOrg,
    pub(super) teams: Vec<SavedTeam>,
    pub(super) players: Vec<SavedPlayer>,
    /// Whether the history has all been played.
    pub(super) played: bool,
    /// Where the history was ended short of `today`, by `--end-here` (decision 0171).
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub(super) ended: Option<OffsetDateTime>,
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct SavedPerson {
    pub(super) name: String,
    pub(super) slot: String,
    pub(super) groups: Vec<String>,
    pub(super) id: String,
    pub(super) mailbox: String,
    /// The device's folder, under the fixture's `devices`.
    pub(super) device: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct SavedOrg {
    pub(super) owner: SavedPerson,
    pub(super) claude: SavedPerson,
    pub(super) folders: BTreeMap<String, String>,
    pub(super) labels: BTreeMap<String, String>,
    pub(super) mail_domain: String,
    pub(super) everyone: String,
    /// The mail domain's DNS records, as (name, type, value), which the fixture's DNS serves.
    pub(super) records: Vec<(String, String, String)>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct SavedTeam {
    /// The team's product, and its people's names, in the script's order.
    pub(super) product: String,
    pub(super) names: Vec<String>,
    pub(super) other: bool,
    /// The team's own people; the Owner and Claude follow them, as the timeline expects.
    pub(super) people: Vec<SavedPerson>,
    pub(super) groups: BTreeMap<String, String>,
    /// Role mailboxes by the script's address: (id, audience).
    pub(super) mailboxes: BTreeMap<String, (String, String)>,
    pub(super) channels: BTreeMap<String, String>,
    /// The people `@` mentions name: (id, name).
    pub(super) mentionable: Vec<(String, String)>,
    pub(super) issue_list: String,
    pub(super) space: String,
    pub(super) milestones: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct SavedPlayer {
    pub(super) made: Vec<Option<String>>,
    pub(super) directs: Vec<(Vec<usize>, String)>,
    pub(super) posted: Vec<(String, String, i64)>,
    pub(super) refused: Vec<String>,
    pub(super) issues: BTreeMap<String, u64>,
    pub(super) conversations: BTreeMap<String, String>,
    pub(super) documents: BTreeMap<String, serde_json::Value>,
    pub(super) versions: BTreeMap<String, u64>,
    /// Whether the Owner's state as of today has been set for this team.
    pub(super) finished: bool,
}

impl Saved {
    /// What was saved in `dir`, if anything.
    pub(super) fn load(dir: &Path) -> anyhow::Result<Option<Self>> {
        let path = dir.join(FILE);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(
                serde_json::from_slice(&bytes)
                    .with_context(|| format!("reading {}", path.display()))?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// Saves this in `dir`, in place of what was there, whole or not at all.
    pub(super) fn save(&self, dir: &Path) -> anyhow::Result<()> {
        let path = dir.join(FILE);
        let partial = dir.join(format!("{FILE}.partial"));
        std::fs::write(&partial, serde_json::to_vec(self)?)
            .with_context(|| format!("writing {}", partial.display()))?;
        std::fs::rename(&partial, &path).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }
}
