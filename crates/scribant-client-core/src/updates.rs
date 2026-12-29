//! Which releases this device takes (spec 9.5, decision 0050): Stable, Beta or Nightly.
//!
//! Like the appearance (decision 0046), it belongs to the device, not to an org. It is kept in
//! `updates.json` in the data directory. The app's updater reads it to choose which items of
//! the appcast it may install; the core knows nothing else about updates.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{ClientError, Result};

/// The file in the data directory.
const FILE: &str = "updates.json";

/// A release channel (spec 9.5). Each takes the releases of the channels before it: Beta takes
/// Stable's too, and Nightly takes both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum UpdateChannel {
    /// Monthly releases, matching the server's. The default.
    #[default]
    Stable,
    /// Releases being tried before they become Stable.
    Beta,
    /// Each change as it is merged.
    Nightly,
}

impl UpdateChannel {
    /// The appcast channels this one takes, besides the items with no channel, which are
    /// Stable's.
    #[must_use]
    pub fn appcast_channels(self) -> &'static [&'static str] {
        match self {
            Self::Stable => &[],
            Self::Beta => &["beta"],
            Self::Nightly => &["beta", "nightly"],
        }
    }
}

/// The update settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateSettings {
    /// The channel this device takes releases from.
    pub channel: UpdateChannel,
}

/// The settings, read once and kept, and written through to their file.
#[derive(Debug)]
pub(crate) struct Updates {
    path: PathBuf,
    current: Mutex<UpdateSettings>,
}

impl Updates {
    /// Reads the settings from `data_dir`. A missing file is the defaults; so is one that cannot
    /// be read or is not valid, which is logged and left for the next change to replace. Taking
    /// Stable releases is the safe way to be wrong.
    pub(crate) fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let current = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                tracing::warn!("the update settings are not valid; using the defaults");
                UpdateSettings::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => UpdateSettings::default(),
            Err(error) => {
                tracing::warn!(%error, "the update settings could not be read; using the defaults");
                UpdateSettings::default()
            }
        };
        Self {
            path,
            current: Mutex::new(current),
        }
    }

    pub(crate) fn get(&self) -> Result<UpdateSettings> {
        Ok(*self.lock()?)
    }

    /// Saves `settings`; whether they differ from what was there.
    pub(crate) fn set(&self, settings: UpdateSettings) -> Result<bool> {
        let mut current = self.lock()?;
        if *current == settings {
            return Ok(false);
        }
        let json = serde_json::to_vec_pretty(&settings)
            .map_err(|e| ClientError::Storage(e.to_string()))?;
        // Written beside the file and renamed over it, so a crash leaves the old or the new.
        let partial = self.path.with_extension("json.partial");
        std::fs::write(&partial, json)
            .and_then(|()| std::fs::rename(&partial, &self.path))
            .map_err(|e| ClientError::Storage(format!("saving the update settings: {e}")))?;
        *current = settings;
        Ok(true)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, UpdateSettings>> {
        self.current
            .lock()
            .map_err(|_| ClientError::Storage("the update settings' lock was poisoned".into()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn starts_on_stable_and_keeps_the_channel_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let updates = Updates::open(dir.path());
        assert_eq!(updates.get().unwrap().channel, UpdateChannel::Stable);

        let nightly = UpdateSettings {
            channel: UpdateChannel::Nightly,
        };
        assert!(updates.set(nightly).unwrap());
        assert!(
            !updates.set(nightly).unwrap(),
            "the same again is no change"
        );
        assert_eq!(Updates::open(dir.path()).get().unwrap(), nightly);
        assert!(!dir.path().join("updates.json.partial").exists());
    }

    #[test]
    fn a_file_that_is_not_valid_is_stable() {
        let dir = tempfile::tempdir().unwrap();
        for bad in [&b"{not json"[..], br#"{"channel": "canary"}"#, b"[]"] {
            std::fs::write(dir.path().join(FILE), bad).unwrap();
            assert_eq!(
                Updates::open(dir.path()).get().unwrap(),
                UpdateSettings::default()
            );
        }
    }

    #[test]
    fn each_channel_takes_the_releases_of_the_steadier_ones() {
        assert!(UpdateChannel::Stable.appcast_channels().is_empty());
        assert_eq!(UpdateChannel::Beta.appcast_channels(), ["beta"]);
        assert_eq!(
            UpdateChannel::Nightly.appcast_channels(),
            ["beta", "nightly"]
        );
    }
}
