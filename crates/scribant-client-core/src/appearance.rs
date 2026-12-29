//! How Scribant looks on this device (spec 9.7, decisions 0046 and 0105): the theme, whether it
//! shows its light mode, its dark mode or the one the system is showing, the density, and an
//! accent in place of the theme's own.
//!
//! It belongs to the device, not to an org: one person's Mac looks the same whichever org is
//! open. It is kept in `appearance.json` in the data directory, beside the accounts, and holds
//! nothing about any org. The core does not know the themes, which live in `@scribant/tokens`;
//! it checks only that each id could be one, and the UI uses its default for an id it does not
//! know, such as a team theme that has since been removed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{ClientError, Result};

/// The file in the data directory.
const FILE: &str = "appearance.json";

/// The longest id a theme or an accent may have.
const MAX_ID: usize = 64;

/// How much is shown at once (spec 9.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Density {
    /// The default.
    #[default]
    Comfortable,
    /// Tighter spacing, for more on screen.
    Compact,
}

/// Which of a theme's two modes shows (decision 0105).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    /// The one the system is showing, as an Apple app does.
    #[default]
    Auto,
    /// Light, whatever the system shows.
    Light,
    /// Dark, whatever the system shows.
    Dark,
}

/// The appearance settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceView {
    /// The theme.
    pub theme: String,
    /// Which of its modes shows.
    pub mode: ThemeMode,
    /// The density.
    pub density: Density,
    /// An accent in place of the theme's own, or none for the theme's own.
    pub accent: Option<String>,
}

impl Default for AppearanceView {
    /// Fjord, light or dark as the system is.
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.into(),
            mode: ThemeMode::Auto,
            density: Density::Comfortable,
            accent: None,
        }
    }
}

/// The theme a new client starts with (spec 9.7).
const DEFAULT_THEME: &str = "fjord";

/// The settings file as it may be on disk: as now, or as it was before every theme had a light
/// and a dark mode (decision 0046), when it named a theme, or a light and a dark theme to follow
/// the system with. Night shift, the one dark theme then, is now Plasma's dark mode.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    theme: String,
    mode: Option<ThemeMode>,
    density: Density,
    accent: Option<String>,
    follow_system: Option<bool>,
    light: Option<String>,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.into(),
            mode: None,
            density: Density::Comfortable,
            accent: None,
            follow_system: None,
            light: None,
        }
    }
}

/// The id Night shift had.
const NIGHT_SHIFT: &str = "night-shift";

impl From<Stored> for AppearanceView {
    fn from(stored: Stored) -> Self {
        let (theme, mode) = match (stored.mode, stored.follow_system) {
            (Some(mode), _) => (stored.theme, mode),
            // A file that says neither is a new one with settings left out.
            (None, None) => (stored.theme, ThemeMode::Auto),
            // The old file, following the system: the theme it showed by day, in both modes.
            (None, Some(true)) => (
                stored.light.unwrap_or_else(|| DEFAULT_THEME.into()),
                ThemeMode::Auto,
            ),
            // The old file, with one theme: that theme, in the mode it was.
            (None, Some(false)) if stored.theme == NIGHT_SHIFT => {
                ("plasma".into(), ThemeMode::Dark)
            }
            (None, Some(false)) => (stored.theme, ThemeMode::Light),
        };
        Self {
            theme,
            mode,
            density: stored.density,
            accent: stored.accent,
        }
    }
}

impl AppearanceView {
    /// Refuses an id that is not lower-case letters, digits and hyphens, starting with a
    /// letter: the form of every theme and accent id, and safe in an attribute selector.
    fn check(&self) -> Result<()> {
        let ids = std::iter::once(&self.theme).chain(self.accent.as_ref());
        for id in ids {
            let mut chars = id.chars();
            let starts = chars.next().is_some_and(|c| c.is_ascii_lowercase());
            let rest = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !starts || !rest || id.len() > MAX_ID {
                return Err(ClientError::NotAllowed(format!(
                    "{id:?} is not a theme or accent id"
                )));
            }
        }
        Ok(())
    }
}

/// The settings, read once and kept, and written through to their file.
#[derive(Debug)]
pub(crate) struct Appearance {
    path: PathBuf,
    current: Mutex<AppearanceView>,
}

impl Appearance {
    /// Reads the settings from `data_dir`. A missing file is the defaults; so is a file that
    /// cannot be read or is not valid, which is logged and left for the next change to replace,
    /// since looking different is better than not starting.
    pub(crate) fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let current = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Stored>(&bytes).map(AppearanceView::from) {
                Ok(read) if read.check().is_ok() => read,
                Ok(_) | Err(_) => {
                    tracing::warn!("the appearance settings are not valid; using the defaults");
                    AppearanceView::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => AppearanceView::default(),
            Err(error) => {
                tracing::warn!(%error, "the appearance settings could not be read; using the defaults");
                AppearanceView::default()
            }
        };
        Self {
            path,
            current: Mutex::new(current),
        }
    }

    pub(crate) fn get(&self) -> Result<AppearanceView> {
        Ok(self.lock()?.clone())
    }

    /// Checks and saves `settings`; whether they differ from what was there.
    pub(crate) fn set(&self, settings: AppearanceView) -> Result<bool> {
        settings.check()?;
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
            .map_err(|e| ClientError::Storage(format!("saving the appearance settings: {e}")))?;
        *current = settings;
        Ok(true)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, AppearanceView>> {
        self.current
            .lock()
            .map_err(|_| ClientError::Storage("the appearance settings' lock was poisoned".into()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn starts_from_the_defaults_and_keeps_what_is_set() {
        let dir = tempfile::tempdir().unwrap();
        let appearance = Appearance::open(dir.path());
        assert_eq!(appearance.get().unwrap(), AppearanceView::default());

        let chosen = AppearanceView {
            theme: "paper".into(),
            mode: ThemeMode::Dark,
            density: Density::Compact,
            accent: Some("violet".into()),
        };
        assert!(appearance.set(chosen.clone()).unwrap());
        assert!(
            !appearance.set(chosen.clone()).unwrap(),
            "the same again is no change"
        );
        assert_eq!(Appearance::open(dir.path()).get().unwrap(), chosen);
        assert!(!dir.path().join("appearance.json.partial").exists());
    }

    #[test]
    fn refuses_an_id_that_could_not_be_a_theme() {
        let dir = tempfile::tempdir().unwrap();
        let appearance = Appearance::open(dir.path());
        for id in ["", "Paper", "1st", "x\"] body {", &"a".repeat(65)] {
            let theme = AppearanceView {
                theme: id.into(),
                ..AppearanceView::default()
            };
            assert!(appearance.set(theme).is_err(), "{id:?}");
            let accent = AppearanceView {
                accent: Some(id.into()),
                ..AppearanceView::default()
            };
            assert!(appearance.set(accent).is_err(), "{id:?}");
        }
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn a_file_that_is_not_valid_is_the_defaults_and_the_next_change_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        for bad in [&b"{not json"[..], br#"{"theme": "../../x"}"#] {
            std::fs::write(dir.path().join(FILE), bad).unwrap();
            let appearance = Appearance::open(dir.path());
            assert_eq!(appearance.get().unwrap(), AppearanceView::default());
        }
        let appearance = Appearance::open(dir.path());
        let dark = AppearanceView {
            mode: ThemeMode::Dark,
            ..AppearanceView::default()
        };
        appearance.set(dark.clone()).unwrap();
        assert_eq!(Appearance::open(dir.path()).get().unwrap(), dark);
    }

    #[test]
    fn a_setting_missing_from_the_file_takes_its_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), br#"{"density": "compact"}"#).unwrap();
        let read = Appearance::open(dir.path()).get().unwrap();
        assert_eq!(read.density, Density::Compact);
        assert_eq!(read.theme, "fjord");
        assert_eq!(read.mode, ThemeMode::Auto);
    }

    #[test]
    fn a_file_from_before_themes_had_modes_keeps_what_it_showed() {
        let read = |json: &str| {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join(FILE), json).unwrap();
            let read = Appearance::open(dir.path()).get().unwrap();
            (read.theme, read.mode, read.density, read.accent)
        };
        let none = None::<String>;
        // Following the system: the theme by day, now in both modes.
        assert_eq!(
            read(
                r#"{"followSystem": true, "theme": "fjord", "light": "paper", "dark": "night-shift",
                    "density": "compact", "accent": "teal"}"#
            ),
            (
                "paper".into(),
                ThemeMode::Auto,
                Density::Compact,
                Some("teal".into())
            )
        );
        // One theme: itself in light, and Night shift as Plasma in dark.
        assert_eq!(
            read(
                r#"{"followSystem": false, "theme": "paper", "light": "fjord", "dark": "night-shift"}"#
            ),
            (
                "paper".into(),
                ThemeMode::Light,
                Density::Comfortable,
                none.clone()
            )
        );
        assert_eq!(
            read(
                r#"{"followSystem": false, "theme": "night-shift", "light": "fjord", "dark": "night-shift"}"#
            ),
            (
                "plasma".into(),
                ThemeMode::Dark,
                Density::Comfortable,
                none.clone()
            )
        );
        // The old default, written out or left out.
        assert_eq!(
            read(r#"{"followSystem": true}"#),
            ("fjord".into(), ThemeMode::Auto, Density::Comfortable, none)
        );
    }
}
