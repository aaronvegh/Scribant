//! The Mac menu bar (spec 9.2, decision 0047) and the Settings window.
//!
//! The UI describes the menu bar, with its words already in the person's language (decision
//! 0045) and its shortcuts in the `aria-keyshortcuts` form the components show ("Meta+Shift+["),
//! and sends it again whenever what the menus show changes: the open apps, the orgs, the
//! layout. This module checks the description and builds the native menu from it. Choosing an
//! item sends its id back to the UI as a `menu` event, except for the standard items macOS
//! handles itself (Copy, Hide, Quit and the rest), and except for Close in a window other than
//! the main one, which closes that window.

#![cfg_attr(
    mobile,
    allow(
        dead_code,
        reason = "iOS has no menu bar, but the UI is one and describes its menus all the same: the description's types and names stay, unused there"
    )
)]

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The event that carries a chosen menu item to the UI.
pub(crate) const MENU_EVENT: &str = "menu";

/// The main window's label, from `tauri.conf.json`.
pub(crate) const MAIN_WINDOW: &str = "main";

/// The Settings window's label.
pub(crate) const SETTINGS_WINDOW: &str = "settings";

/// The id of the item that closes the focused app, or the focused window if it is not the main one.
pub(crate) const CLOSE_ID: &str = "close";

/// The longest id or label accepted.
const MAX_TEXT: usize = 200;
/// The most entries in one menu, and the deepest submenu.
const MAX_ENTRIES: usize = 100;
const MAX_DEPTH: usize = 3;

/// The menu bar: its menus from left to right, the app's own menu first.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MenuBar {
    pub menus: Vec<TopMenu>,
}

/// One menu in the bar.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TopMenu {
    pub label: String,
    pub entries: Vec<MenuEntry>,
    /// The Window menu, to which macOS adds the list of open windows.
    #[serde(default)]
    pub window_menu: bool,
}

/// An entry in a menu.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum MenuEntry {
    /// An item the UI acts on when it is chosen.
    #[serde(rename_all = "camelCase")]
    Item {
        /// What the `menu` event names when it is chosen.
        id: String,
        label: String,
        /// In the `aria-keyshortcuts` form, such as `Meta+Alt+1`.
        shortcut: Option<String>,
        enabled: bool,
        /// Given for an item with a check mark, such as the current layout.
        checked: Option<bool>,
    },
    Separator,
    Submenu {
        label: String,
        entries: Vec<MenuEntry>,
    },
    /// An item macOS provides and acts on itself, under the UI's label.
    Standard {
        item: StandardItem,
        label: String,
    },
}

/// The items macOS provides. Close Window is not one: its ⌘W is Scribant's own Close, which
/// closes the focused app first ([`CLOSE_ID`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum StandardItem {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Minimize,
    Zoom,
    Fullscreen,
    BringAllToFront,
}

/// A menu item chosen, as the `menu` event carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MenuChosen {
    pub id: String,
    /// The label of the window in front when it was chosen, if one was: a message window acts
    /// on Mail's commands itself.
    pub window: Option<String>,
}

/// Why a menu bar was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Keys a shortcut may end with, besides a letter or a digit: those every Mac keyboard layout
/// can type with the menu's modifiers, and that the native menu can draw.
const PUNCTUATION: &[char] = &['`', '\\', '[', ']', ',', '=', '-', '.', '\'', ';', '/'];
const MODIFIERS: &[&str] = &["Control", "Alt", "Shift", "Meta"];

/// Checks a shortcut in the `aria-keyshortcuts` form: one or more modifiers, each once, then a
/// letter, a digit or one of [`PUNCTUATION`]. The native menu ignores one it cannot read, so a
/// typo would leave an item without its shortcut; this refuses it instead.
pub(crate) fn check_shortcut(shortcut: &str) -> Result<(), Refused> {
    let refuse = || Refused(format!("{shortcut:?} is not a shortcut the menu can show"));
    let (modifiers, key) = shortcut.rsplit_once('+').ok_or_else(refuse)?;
    let modifiers: Vec<&str> = modifiers.split('+').collect();
    let unique: HashSet<&&str> = modifiers.iter().collect();
    if unique.len() != modifiers.len() || !modifiers.iter().all(|m| MODIFIERS.contains(m)) {
        return Err(refuse());
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None)
            if c.is_ascii_uppercase() || c.is_ascii_digit() || PUNCTUATION.contains(&c) =>
        {
            Ok(())
        }
        _ => Err(refuse()),
    }
}

fn check_text(what: &str, text: &str) -> Result<(), Refused> {
    if text.trim().is_empty() || text.len() > MAX_TEXT || text.chars().any(char::is_control) {
        return Err(Refused(format!(
            "{what} {text:?} is empty, too long or not plain text"
        )));
    }
    Ok(())
}

/// Checks the whole bar: plain labels, ids of items unique, each shortcut readable and given
/// once, and no menu too long or too deep.
pub(crate) fn check(bar: &MenuBar) -> Result<(), Refused> {
    fn entries<'a>(
        list: &'a [MenuEntry],
        depth: usize,
        ids: &mut HashSet<&'a str>,
        shortcuts: &mut HashSet<&'a str>,
    ) -> Result<(), Refused> {
        if list.len() > MAX_ENTRIES || depth > MAX_DEPTH {
            return Err(Refused("a menu is too long or too deep".into()));
        }
        for entry in list {
            match entry {
                MenuEntry::Item {
                    id,
                    label,
                    shortcut,
                    ..
                } => {
                    check_text("the id", id)?;
                    check_text("the label", label)?;
                    if !ids.insert(id) {
                        return Err(Refused(format!("the id {id:?} is given twice")));
                    }
                    if let Some(shortcut) = shortcut {
                        check_shortcut(shortcut)?;
                        if !shortcuts.insert(shortcut) {
                            return Err(Refused(format!(
                                "the shortcut {shortcut:?} is given twice"
                            )));
                        }
                    }
                }
                MenuEntry::Separator => {}
                MenuEntry::Submenu {
                    label,
                    entries: inner,
                } => {
                    check_text("the label", label)?;
                    entries(inner, depth + 1, ids, shortcuts)?;
                }
                MenuEntry::Standard { label, .. } => check_text("the label", label)?,
            }
        }
        Ok(())
    }
    if bar.menus.is_empty() || bar.menus.len() > MAX_ENTRIES {
        return Err(Refused("the menu bar has no menus, or too many".into()));
    }
    let (mut ids, mut shortcuts) = (HashSet::new(), HashSet::new());
    for menu in &bar.menus {
        check_text("the label", &menu.label)?;
        entries(&menu.entries, 1, &mut ids, &mut shortcuts)?;
    }
    Ok(())
}

/// Checks a context menu: standard items and separators only, each labelled in plain text, so
/// that what a right-click offers is what macOS itself acts on (Cut, Copy, Paste), never an
/// item of the menu bar's.
pub(crate) fn check_context(list: &[MenuEntry]) -> Result<(), Refused> {
    if list.is_empty() || list.len() > MAX_ENTRIES {
        return Err(Refused("a context menu has no entries, or too many".into()));
    }
    for entry in list {
        match entry {
            MenuEntry::Standard { label, .. } => check_text("the label", label)?,
            MenuEntry::Separator => {}
            MenuEntry::Item { .. } | MenuEntry::Submenu { .. } => {
                return Err(Refused(
                    "a context menu holds standard items and separators only".into(),
                ));
            }
        }
    }
    Ok(())
}

/// The event that tells an open Settings window which section to show.
pub(crate) const SECTION_EVENT: &str = "settingsSection";

/// Whether `section` could name a Settings section: lower-case letters and hyphens, as the UI's
/// section ids are, and so safe in the page's address.
fn is_section(section: &str) -> bool {
    !section.is_empty()
        && section.len() <= 32
        && section.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

/// The menu bar, context menus and the Settings window themselves: the Mac's.
#[cfg(desktop)]
mod native {
    use tauri::menu::{
        AboutMetadata, CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu,
    };
    use tauri::{AppHandle, Emitter as _, Manager as _, Runtime, WebviewUrl, WebviewWindowBuilder};

    use super::{
        CLOSE_ID, MAIN_WINDOW, MENU_EVENT, MenuBar, MenuChosen, MenuEntry, Refused, SECTION_EVENT,
        SETTINGS_WINDOW, StandardItem, check, check_context, check_text, is_section,
    };

    type Built<R> = Box<dyn IsMenuItem<R>>;

    fn build_entries<R: Runtime>(
        app: &AppHandle<R>,
        list: &[MenuEntry],
    ) -> tauri::Result<Vec<Built<R>>> {
        list.iter().map(|entry| build_entry(app, entry)).collect()
    }

    fn build_entry<R: Runtime>(app: &AppHandle<R>, entry: &MenuEntry) -> tauri::Result<Built<R>> {
        Ok(match entry {
            MenuEntry::Item {
                id,
                label,
                shortcut,
                enabled,
                checked: None,
            } => Box::new(MenuItem::with_id(
                app,
                id.as_str(),
                label,
                *enabled,
                shortcut.as_deref(),
            )?),
            MenuEntry::Item {
                id,
                label,
                shortcut,
                enabled,
                checked: Some(checked),
            } => Box::new(CheckMenuItem::with_id(
                app,
                id.as_str(),
                label,
                *enabled,
                *checked,
                shortcut.as_deref(),
            )?),
            MenuEntry::Separator => Box::new(PredefinedMenuItem::separator(app)?),
            MenuEntry::Submenu { label, entries } => {
                let items = build_entries(app, entries)?;
                Box::new(Submenu::with_items(app, label, true, &refs(&items))?)
            }
            MenuEntry::Standard { item, label } => Box::new(standard(app, *item, label)?),
        })
    }

    fn refs<R: Runtime>(items: &[Built<R>]) -> Vec<&dyn IsMenuItem<R>> {
        items.iter().map(AsRef::as_ref).collect()
    }

    fn standard<R: Runtime>(
        app: &AppHandle<R>,
        item: StandardItem,
        label: &str,
    ) -> tauri::Result<PredefinedMenuItem<R>> {
        let text = Some(label);
        match item {
            StandardItem::About => {
                let about = AboutMetadata {
                    name: Some(app.package_info().name.clone()),
                    version: Some(app.package_info().version.to_string()),
                    license: Some("AGPL-3.0-or-later".into()),
                    ..AboutMetadata::default()
                };
                PredefinedMenuItem::about(app, text, Some(about))
            }
            StandardItem::Services => PredefinedMenuItem::services(app, text),
            StandardItem::Hide => PredefinedMenuItem::hide(app, text),
            StandardItem::HideOthers => PredefinedMenuItem::hide_others(app, text),
            StandardItem::ShowAll => PredefinedMenuItem::show_all(app, text),
            StandardItem::Quit => PredefinedMenuItem::quit(app, text),
            StandardItem::Undo => PredefinedMenuItem::undo(app, text),
            StandardItem::Redo => PredefinedMenuItem::redo(app, text),
            StandardItem::Cut => PredefinedMenuItem::cut(app, text),
            StandardItem::Copy => PredefinedMenuItem::copy(app, text),
            StandardItem::Paste => PredefinedMenuItem::paste(app, text),
            StandardItem::SelectAll => PredefinedMenuItem::select_all(app, text),
            StandardItem::Minimize => PredefinedMenuItem::minimize(app, text),
            StandardItem::Zoom => PredefinedMenuItem::maximize(app, text),
            StandardItem::Fullscreen => PredefinedMenuItem::fullscreen(app, text),
            StandardItem::BringAllToFront => PredefinedMenuItem::bring_all_to_front(app, text),
        }
    }

    /// Checks `bar` and makes it the app's menu bar.
    pub(crate) fn set<R: Runtime>(app: &AppHandle<R>, bar: &MenuBar) -> Result<(), Refused> {
        check(bar)?;
        let failed = |e: tauri::Error| Refused(format!("the menu could not be built: {e}"));
        let menu = Menu::new(app).map_err(failed)?;
        for top in &bar.menus {
            let items = build_entries(app, &top.entries).map_err(failed)?;
            let submenu =
                Submenu::with_items(app, &top.label, true, &refs(&items)).map_err(failed)?;
            if top.window_menu {
                #[cfg(target_os = "macos")]
                submenu.set_as_windows_menu_for_nsapp().map_err(failed)?;
            }
            menu.append(&submenu).map_err(failed)?;
        }
        app.set_menu(menu).map_err(failed)?;
        Ok(())
    }

    /// Checks `entries` and shows them as a native menu at the pointer in `window`: what a
    /// right-click offers in place of the web view's own menu, whose Reload and Inspect have no place
    /// in an app.
    pub(crate) fn pop_up<R: Runtime>(
        window: &tauri::WebviewWindow<R>,
        entries: &[MenuEntry],
    ) -> Result<(), Refused> {
        check_context(entries)?;
        let failed = |e: tauri::Error| Refused(format!("the menu could not be shown: {e}"));
        let items = build_entries(window.app_handle(), entries).map_err(failed)?;
        let menu = Menu::with_items(window.app_handle(), &refs(&items)).map_err(failed)?;
        window.popup_menu(&menu).map_err(failed)
    }

    /// What happens when an item is chosen: Close shuts a window other than the main one; every
    /// other item goes to the UI.
    pub(crate) fn chosen<R: Runtime>(app: &AppHandle<R>, id: &str) {
        let focused = app
            .webview_windows()
            .into_values()
            .find(|w| w.is_focused().unwrap_or(false));
        if id == CLOSE_ID
            && let Some(window) = focused.as_ref().filter(|w| w.label() != MAIN_WINDOW)
        {
            if let Err(error) = window.close() {
                tracing::warn!(%error, "closing a window from the menu");
            }
            return;
        }
        let chosen = MenuChosen {
            id: id.to_owned(),
            window: focused.map(|w| w.label().to_owned()),
        };
        if let Err(error) = app.emit(MENU_EVENT, chosen) {
            tracing::warn!(%error, "telling the UI a menu item was chosen");
        }
    }

    /// Opens the Settings window on `section`, titled `title`, or brings it forward and shows that
    /// section.
    pub(crate) fn open_settings<R: Runtime>(
        app: &AppHandle<R>,
        title: &str,
        section: &str,
    ) -> Result<(), Refused> {
        check_text("the title", title)?;
        if !is_section(section) {
            return Err(Refused(format!("{section:?} is not a Settings section")));
        }
        let failed =
            |e: tauri::Error| Refused(format!("the Settings window could not be opened: {e}"));
        if let Some(window) = app.get_webview_window(SETTINGS_WINDOW) {
            window.set_title(title).map_err(failed)?;
            window.unminimize().map_err(failed)?;
            app.emit_to(SETTINGS_WINDOW, SECTION_EVENT, section)
                .map_err(failed)?;
            return window.set_focus().map_err(failed);
        }
        WebviewWindowBuilder::new(
            app,
            SETTINGS_WINDOW,
            WebviewUrl::App(format!("settings.html#{section}").into()),
        )
        .title(title)
        .inner_size(760.0, 560.0)
        .min_inner_size(600.0, 420.0)
        .minimizable(false)
        .maximizable(false)
        .build()
        .map_err(failed)?;
        Ok(())
    }
}

/// iOS and iPadOS have no menu bar. The UI still describes its menus, since it is one UI; here
/// that comes to nothing. Settings is a window, as on the Mac, which the shell shows as a sheet of
/// the system's (decision 0129).
#[cfg(mobile)]
mod native {
    use tauri::{AppHandle, Manager as _, Runtime, WebviewUrl, WebviewWindowBuilder};

    use super::{
        MenuBar, MenuEntry, Refused, SETTINGS_WINDOW, check, check_context, check_text, is_section,
    };

    /// Checks the description, as the Mac does, and builds nothing.
    pub(crate) fn set<R: Runtime>(_app: &AppHandle<R>, bar: &MenuBar) -> Result<(), Refused> {
        check(bar)
    }

    /// There are no native context menus here: the UI shows its own.
    pub(crate) fn pop_up<R: Runtime>(
        _window: &tauri::WebviewWindow<R>,
        list: &[MenuEntry],
    ) -> Result<(), Refused> {
        check_context(list)?;
        Err(Refused("this device has no context menus".into()))
    }

    /// Opens Settings on `section`, which the shell shows as a sheet. The page titles itself,
    /// which a sheet's bar shows.
    pub(crate) fn open_settings<R: Runtime>(
        app: &AppHandle<R>,
        title: &str,
        section: &str,
    ) -> Result<(), Refused> {
        check_text("the title", title)?;
        if !is_section(section) {
            return Err(Refused(format!("{section:?} is not a Settings section")));
        }
        let failed = |e: tauri::Error| Refused(format!("Settings could not be opened: {e}"));
        let page = format!("settings.html#{section}");
        // Closed, the window waits at a blank page (`sheet`); while it is open its sheet covers
        // the app, so nothing asks for it.
        if let Some(window) = app.get_webview_window(SETTINGS_WINDOW) {
            return crate::sheet::reopen(&window, &page).map_err(failed);
        }
        WebviewWindowBuilder::new(app, SETTINGS_WINDOW, WebviewUrl::App(page.into()))
            .build()
            .map_err(failed)?;
        Ok(())
    }
}

#[cfg(desktop)]
pub(crate) use native::chosen;
pub(crate) use native::{open_settings, pop_up, set};

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn item(id: &str, shortcut: Option<&str>) -> MenuEntry {
        MenuEntry::Item {
            id: id.into(),
            label: "Label".into(),
            shortcut: shortcut.map(Into::into),
            enabled: true,
            checked: None,
        }
    }

    #[test]
    fn a_settings_section_is_a_plain_id() {
        assert!(is_section("updates"));
        assert!(is_section("appearance"));
        for bad in ["", "Updates", "a#b", "../x", "a b", &"a".repeat(33)] {
            assert!(!is_section(bad), "{bad:?}");
        }
    }

    fn bar(entries: Vec<MenuEntry>) -> MenuBar {
        MenuBar {
            menus: vec![TopMenu {
                label: "Scribant".into(),
                entries,
                window_menu: false,
            }],
        }
    }

    #[test]
    fn shortcuts_are_read_as_the_components_write_them() {
        for good in [
            "Meta+1",
            "Meta+Alt+1",
            "Shift+Meta+[",
            "Control+Meta+9",
            "Meta+,",
            "Meta+W",
            "Shift+Meta+]",
        ] {
            assert_eq!(check_shortcut(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "W",
            "Meta+",
            "Meta+w",
            "Meta+Meta+W",
            "Cmd+W",
            "Meta+F13",
            "Meta+Enter",
            "Meta++",
            "Meta+é",
        ] {
            assert!(check_shortcut(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_bar_with_a_repeated_id_or_shortcut_or_a_bad_label_is_refused() {
        assert_eq!(
            check(&bar(vec![
                item("a", Some("Meta+1")),
                MenuEntry::Separator,
                item("b", Some("Meta+2"))
            ])),
            Ok(())
        );
        assert!(check(&bar(vec![item("a", None), item("a", None)])).is_err());
        assert!(
            check(&bar(vec![
                item("a", Some("Meta+1")),
                item("b", Some("Meta+1"))
            ]))
            .is_err()
        );
        let nested = MenuEntry::Submenu {
            label: "Orgs".into(),
            entries: vec![item("a", Some("Meta+1"))],
        };
        assert!(
            check(&bar(vec![nested, item("b", Some("Meta+1"))])).is_err(),
            "across submenus too"
        );
        assert!(check(&bar(vec![item("", None)])).is_err());
        assert!(
            check(&bar(vec![MenuEntry::Standard {
                item: StandardItem::Copy,
                label: "Co\npy".into()
            }]))
            .is_err()
        );
        assert!(check(&MenuBar { menus: vec![] }).is_err());
        let mut deep = item("deep", None);
        for _ in 0..MAX_DEPTH {
            deep = MenuEntry::Submenu {
                label: "More".into(),
                entries: vec![deep],
            };
        }
        assert!(check(&bar(vec![deep])).is_err());
    }

    #[test]
    fn a_context_menu_holds_only_what_macos_acts_on() {
        let copy = MenuEntry::Standard {
            item: StandardItem::Copy,
            label: "Copy".into(),
        };
        assert_eq!(check_context(&[copy.clone(), MenuEntry::Separator]), Ok(()));
        assert!(check_context(&[]).is_err());
        assert!(check_context(&[copy, item("mode-focus", None)]).is_err());
        assert!(
            check_context(&[MenuEntry::Submenu {
                label: "More".into(),
                entries: vec![],
            }])
            .is_err()
        );
        assert!(
            check_context(&[MenuEntry::Standard {
                item: StandardItem::Paste,
                label: " ".into(),
            }])
            .is_err()
        );
    }

    #[test]
    fn the_ui_describes_entries_by_kind() {
        let parsed: MenuBar = serde_json::from_str(
            r#"{"menus":[{"label":"Edit","entries":[
                {"kind":"standard","item":"selectAll","label":"Select All"},
                {"kind":"separator"},
                {"kind":"item","id":"mode-focus","label":"Focus","shortcut":"Meta+Alt+1","enabled":true,"checked":true}
            ]}]}"#,
        )
        .unwrap();
        assert_eq!(check(&parsed), Ok(()));
        assert!(matches!(
            parsed.menus[0].entries[2],
            MenuEntry::Item {
                checked: Some(true),
                ..
            }
        ));
    }
}
