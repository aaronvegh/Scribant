//! iOS's own shell round the page (spec 9.2, 9.6; decisions 0125 to 0128): what the page may
//! tell the system's tab bar, navigation stacks and split view, and what the system tells it.
//!
//! On iOS and iPadOS the navigation at the top level is the system's. A plugin in Swift
//! built the containers and drew the bars; the page describes them. Everything the page sends
//! crosses here first:
//!
//! - The page calls a command of the plugin `scribant-shell`.
//! - [`gate`] reads it as one of the types below and checks it. What does not fit is refused,
//!   and never reaches the system's side.
//! - What fits is passed on by Tauri, unchanged, to the Swift method of the same name.
//!
//! The page is our own code, but it shows what other people wrote, so the boundary is held as
//! any other: a page that had been led astray could at worst rename a tab from a short list of
//! symbols and bounded text. It cannot name a selector, an image file or a colour space, nor
//! make the system lay out a thousand tabs.
//!
//! What the system tells the page ([`ShellEvent`]) is written by the system's side and only
//! described here, for the bridge's types. `shell/contract` holds examples of every message,
//! which the tests here read. The system's side was Swift, for iOS, and went when the native
//! app took the Tauri app's place there (decisions 0186, 0187); the gate and the contract stay
//! with the frozen app, for a shell on another platform to be written against.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The plugin's name: in the page's `plugin:scribant-shell|…`, in the capabilities and in Swift.
pub(crate) const PLUGIN: &str = "scribant-shell";

// `COMMANDS`: the plugin's commands, as the page names them. The build script reads the same
// file for the permissions, so the two cannot differ.
include!("shell_commands.rs");

const SET_TABS: &str = "set_tabs";
const SET_STACK: &str = "set_stack";
const COVER: &str = "cover";
const SET_TINT: &str = "set_tint";
const WATCH: &str = "watch";
const DETAIL_WATCH: &str = "detail_watch";
const DETAIL_COVER: &str = "detail_cover";
const DETAIL_DRAWN: &str = "detail_drawn";
const MENU: &str = "menu";
const DETAIL_MENU: &str = "detail_menu";
const MAIN_MENU: &str = "main_menu";
const GO_TO: &str = "go_to";
const SCAN: &str = "scan";
const SHEET_WATCH: &str = "sheet_watch";
const SHEET_STACK: &str = "sheet_stack";
const SHEET_COVER: &str = "sheet_cover";
const PICK_PHOTOS: &str = "pick_photos";
const TAKE_PHOTO: &str = "take_photo";
const REGISTER_PUSH: &str = "register_push";
const HOLD_SWIPE: &str = "hold_swipe";
const SET_UNDO: &str = "set_undo";
const DETAIL_SET_UNDO: &str = "detail_set_undo";
const SHARE_FILE: &str = "share_file";
const DETAIL_SHARE_FILE: &str = "detail_share_file";

/// The main window's label: the whole app, and in two columns the list's (decision 0128).
pub(crate) const MAIN: &str = "main";
/// The label of the window whose web view is the detail column's (decision 0128). On iOS it is
/// made once the main page watches the shell, and the shell takes its web view into the column.
pub(crate) const DETAIL: &str = "detail";
/// The Settings window's label, whose page on iOS is a sheet with screens of its own (decisions
/// 0129 and 0137).
pub(crate) const SETTINGS: &str = "settings";
/// The most screens in the Settings sheet: its sections, one, and a screen within it.
pub(crate) const MAX_SHEET_LEVELS: usize = 4;

/// The most tabs: the org's apps, with room for a team's own (spec 9.6). An iPhone's tab bar
/// shows five, and puts any beyond four under "More".
pub(crate) const MAX_TABS: usize = 12;
/// The most levels in one tab's stack: an app's places, a list and an item, with room for
/// folders within folders (decision 0127).
pub(crate) const MAX_LEVELS: usize = 8;
/// The most items in a bar.
pub(crate) const MAX_ITEMS: usize = 12;
/// The most items in a bar's overflow menu, its submenus' counted, as many as a context menu
/// takes (decision 0146): Mail's holds a conversation's actions, its folders and its labels.
pub(crate) const MAX_OVERFLOW: usize = MAX_MENU;
/// The longest id, in bytes.
pub(crate) const MAX_ID: usize = 64;
/// The longest title, in characters.
pub(crate) const MAX_TITLE: usize = 120;
/// The most photos and videos chosen at once: as many as a message attaches.
pub(crate) const MAX_PICKED: u32 = 20;
/// The folder, in the app's own temporary folder, that the system's side writes what the
/// photo picker and the camera give, each under a random id, for Rust to attach and remove
/// (decision 0142). Swift names the same folder.
pub(crate) const PICKED_FOLDER: &str = "Scribant Picked";
/// The folder, in the app's own temporary folder, that Rust writes a plain copy of a file into,
/// under a random id, for the system's share sheet to give another app; the system's side
/// removes it once the sheet is closed (decision 0150). Swift names the same folder.
pub(crate) const SHARED_FOLDER: &str = "Scribant Shared";
/// The most a tab can count; the system's side shows a large count shortened.
pub(crate) const MAX_COUNT: u32 = 999_999;
/// The most actions in a context menu, its submenus' counted (decision 0133).
pub(crate) const MAX_MENU: usize = 40;
/// The most in the strip across a context menu's top: the system draws four small items in a row.
pub(crate) const MAX_STRIP: usize = 4;
/// The longest emoji in the strip, in bytes: a family of four with skin tones is 41.
pub(crate) const MAX_EMOJI: usize = 64;
/// How far from the page's corner a rectangle may stand, in points, either way.
pub(crate) const MAX_POINTS: f64 = 100_000.0;
/// The most menus of the page's own in the system's menu bar, and the most commands in all of
/// them, submenus' counted (decision 0134): as many as the Mac's menu bar takes.
pub(crate) const MAX_MAIN_MENUS: usize = 8;
pub(crate) const MAX_COMMANDS: usize = 100;
/// The most rows Go To lists at once (decision 0135), and the most sections they stand in.
pub(crate) const MAX_GO_TO_ROWS: usize = 100;
pub(crate) const MAX_GO_TO_SECTIONS: usize = 4;
/// The most characters of the words typed in Go To's field.
pub(crate) const MAX_GO_TO_TEXT: usize = 500;

/// The SF Symbols the page may name: the whole list. A symbol is added here when a tab or an
/// item first needs it, and nowhere else, so the bridge's type, the check and Swift agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub(crate) enum ShellSymbol {
    /// Home.
    #[serde(rename = "house.fill")]
    House,
    /// Chat.
    #[serde(rename = "bubble.left.and.bubble.right.fill")]
    Bubbles,
    /// Mail.
    #[serde(rename = "envelope.fill")]
    Envelope,
    /// Docs.
    #[serde(rename = "doc.text.fill")]
    Document,
    /// Issues.
    #[serde(rename = "ladybug.fill")]
    Ladybug,
    /// An app that names no symbol of its own: a team's.
    #[serde(rename = "square.grid.2x2.fill")]
    Grid,
    /// Ask, in the navigation bar.
    #[serde(rename = "sparkles")]
    Sparkles,
    /// The person, their orgs and Settings.
    #[serde(rename = "person.crop.circle")]
    Person,
    /// Something new to write: a message, as in Apple's Mail and Messages.
    #[serde(rename = "square.and.pencil")]
    Compose,
    /// Something new to add: a document, an issue.
    #[serde(rename = "plus")]
    Plus,
    /// Sharing what is open: a document, as in Apple's Pages.
    #[serde(rename = "square.and.arrow.up")]
    Share,
    /// A document's comments and suggestions.
    #[serde(rename = "text.bubble")]
    Comments,
    /// A document's versions, and in Go To a recent search.
    #[serde(rename = "clock.arrow.circlepath")]
    Versions,
    /// What is known of what is open: its place, its owner, when it changed.
    #[serde(rename = "info.circle")]
    Info,
    /// Closing what is open where there is no way back to close it by.
    #[serde(rename = "xmark")]
    Close,
    /// Who is in a conversation.
    #[serde(rename = "person.2")]
    People,
    /// Starring a conversation.
    #[serde(rename = "star")]
    Star,
    /// A conversation starred, to unstar.
    #[serde(rename = "star.fill")]
    Starred,
    // In context menus (decision 0133).
    /// Editing what was written.
    #[serde(rename = "pencil")]
    Pencil,
    /// Pinning a message to its conversation.
    #[serde(rename = "pin")]
    Pin,
    /// A message pinned, to unpin.
    #[serde(rename = "pin.slash")]
    Unpin,
    /// Saving a message for later.
    #[serde(rename = "bookmark")]
    Bookmark,
    /// A message saved, to unsave.
    #[serde(rename = "bookmark.slash")]
    Unbookmark,
    /// A reminder.
    #[serde(rename = "bell")]
    Bell,
    /// A reminder set, to remove.
    #[serde(rename = "bell.slash")]
    Unbell,
    /// Marking as unread.
    #[serde(rename = "envelope.badge")]
    Unread,
    /// Marking as read.
    #[serde(rename = "envelope.open")]
    Read,
    /// A mail, in a menu.
    #[serde(rename = "envelope")]
    Mail,
    /// Copying a link.
    #[serde(rename = "link")]
    Link,
    /// Deleting, or moving to the Trash.
    #[serde(rename = "trash")]
    Trash,
    /// Replying: to a mail, or to a message in its thread.
    #[serde(rename = "arrowshape.turn.up.left")]
    Reply,
    /// Forwarding a mail.
    #[serde(rename = "arrowshape.turn.up.right")]
    Forward,
    /// Something starred, to unstar, in a menu.
    #[serde(rename = "star.slash")]
    Unstar,
    /// The Inbox.
    #[serde(rename = "tray")]
    Tray,
    /// Archiving, or the Archive.
    #[serde(rename = "archivebox")]
    Archive,
    /// Choosing any emoji to react with.
    #[serde(rename = "face.smiling")]
    Smiley,
    // In Go To (decision 0135).
    /// A channel.
    #[serde(rename = "number")]
    Channel,
    /// A space.
    #[serde(rename = "square.stack.3d.up")]
    Space,
    /// A conversation or a message.
    #[serde(rename = "bubble.left")]
    Message,
    /// A file.
    #[serde(rename = "doc")]
    File,
    /// Searching everything.
    #[serde(rename = "magnifyingglass")]
    Search,
}

impl ShellSymbol {
    /// Every symbol, for the tests that hold the lists together.
    #[cfg(test)]
    pub(crate) const ALL: [Self; 41] = [
        Self::House,
        Self::Bubbles,
        Self::Envelope,
        Self::Document,
        Self::Ladybug,
        Self::Grid,
        Self::Sparkles,
        Self::Person,
        Self::Compose,
        Self::Plus,
        Self::Share,
        Self::Comments,
        Self::Versions,
        Self::Info,
        Self::Close,
        Self::People,
        Self::Star,
        Self::Starred,
        Self::Pencil,
        Self::Pin,
        Self::Unpin,
        Self::Bookmark,
        Self::Unbookmark,
        Self::Bell,
        Self::Unbell,
        Self::Unread,
        Self::Read,
        Self::Mail,
        Self::Link,
        Self::Trash,
        Self::Reply,
        Self::Forward,
        Self::Unstar,
        Self::Tray,
        Self::Archive,
        Self::Smiley,
        Self::Channel,
        Self::Space,
        Self::Message,
        Self::File,
        Self::Search,
    ];
}

/// One tab: a place, not an open app (decision 0124).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellTab {
    /// The app's id. It comes back in [`told::ShellEvent::Tab`].
    pub id: String,
    /// The app's name, as the person reads it.
    pub title: String,
    pub symbol: ShellSymbol,
    /// What is unread there, on the tab's badge; `null` or nought for none.
    pub count: Option<u32>,
}

/// The tab bar: [`set_tabs`](COMMANDS)'s arguments. With no tabs there is no bar, as before
/// anyone has signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellTabs {
    pub tabs: Vec<ShellTab>,
    /// The tab in front: one of `tabs`. `null` leaves the system's choice alone.
    pub front: Option<String>,
}

/// How long an item stays in the bar when room is short: the system moves the lowest into its
/// own "…" menu first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ShellPriority {
    Low,
    Standard,
    High,
}

/// Which end of the bar an item stands at. Where the system stands the bar down the side, the
/// leading end is its top: for going somewhere, before what acts on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ShellPlacement {
    Leading,
    Trailing,
}

/// One item of the navigation bar. It has a symbol and a title both, so the system can show
/// either: the symbol in a bar, the title in a menu and to `VoiceOver`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellBarItem {
    /// It comes back in [`told::ShellEvent::Item`].
    pub id: String,
    pub title: String,
    pub symbol: ShellSymbol,
    pub placement: ShellPlacement,
    /// Items with the same group stand together at their end; an empty group is a group too.
    pub group: String,
    pub priority: ShellPriority,
    /// Kept at the bar's end whatever else gives way: Done, say.
    pub pinned: bool,
    pub enabled: bool,
}

/// One item of the bar's "…" menu, which the system draws, or with `items` a submenu of them,
/// as Mail's Move To lists the folders (decision 0146).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellOverflowItem {
    /// It comes back in [`told::ShellEvent::Item`]. A submenu's is never chosen.
    pub id: String,
    pub title: String,
    pub enabled: bool,
    /// An action that is on, shown with a checkmark: a document's Suggest Changes while
    /// suggesting (decision 0149). Never a submenu.
    pub checked: bool,
    /// A submenu's items, which hold none of their own; none for an action.
    pub items: Vec<ShellOverflowItem>,
}

/// One level of a tab's stack, a screen of the system's with its navigation bar (decision
/// 0127): an app's places, a list, an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellLevel {
    /// Names the level while it is in the stack: the same id is the same screen. An id that
    /// changes is a new screen, pushed in the old one's place.
    pub id: String,
    /// What the screen shows: a channel, a folder, a record. The back button of the screen
    /// over it is named after it. May be empty.
    pub title: String,
    /// A line under the title, for a state the screen is in: a document's "Suggesting"
    /// (decision 0149). May be empty.
    pub subtitle: String,
    pub items: Vec<ShellBarItem>,
    pub overflow: Vec<ShellOverflowItem>,
    /// A screen for a task keeps its items when room is short, and the tab bar gives way, where
    /// the system offers that: the iPhone Duo (decision 0125).
    pub task: bool,
}

/// One tab's stack of screens, the first at the bottom: [`set_stack`](COMMANDS)'s arguments.
/// The system pushes and pops to match it, and puts the page in the screen in front.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellStack {
    /// The tab whose stack it is. It is that tab's whether or not it is in front, so a
    /// description that arrives as the person changes tab cannot land on the wrong one.
    pub tab: String,
    /// At least one.
    pub levels: Vec<ShellLevel>,
    /// In two columns, the first of `levels` in the detail column; those before it are the
    /// list's. As many as there are levels leaves the detail column with nothing chosen. `null`
    /// is one column, the whole stack (decision 0128).
    pub detail: Option<u32>,
    /// What the detail column says while nothing is chosen in it. May be empty.
    pub nothing: String,
    /// How many times the person has chosen something in the list. Where the list lies over
    /// what is chosen, a new count puts it away, though what is chosen is what was (decision
    /// 0131).
    pub chosen: u32,
    /// The name of the button that brings the list over what is chosen, as the screen reader
    /// reads it. May be empty.
    pub sidebar: String,
}

/// [`detail_drawn`](COMMANDS)'s arguments: the detail column's page has drawn these levels of
/// the tab, its first at the bottom, and the column may show them (decision 0128).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellDrawn {
    pub tab: String,
    /// The ids of the levels drawn; none while nothing is chosen.
    pub levels: Vec<String>,
}

/// [`cover`](COMMANDS)'s arguments: the page is about to show another level in this tab, and
/// asks the system to lay a picture of what it shows now over it first (decision 0127).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellCover {
    pub tab: String,
}

/// One screen of the Settings sheet's own stack (decision 0137).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellSheetLevel {
    /// The same id is the same screen.
    pub id: String,
    pub title: String,
}

/// [`sheet_stack`](COMMANDS)'s arguments: the Settings sheet's screens, its list of sections
/// first. The sheet pushes and pops to match, and puts the page in the screen in front.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellSheetStack {
    pub levels: Vec<ShellSheetLevel>,
}

impl ShellSheetStack {
    pub(crate) fn check(&self) -> Result<(), Refused> {
        if self.levels.is_empty() {
            return Err(Refused::Levels);
        }
        if self.levels.len() > MAX_SHEET_LEVELS {
            return Err(Refused::TooMany("screens in the sheet"));
        }
        let mut ids = HashSet::new();
        for level in &self.levels {
            id(&level.id)?;
            title(&level.title, false)?;
            if !ids.insert(level.id.as_str()) {
                return Err(Refused::Levels);
            }
        }
        Ok(())
    }
}

/// [`sheet_cover`](COMMANDS)'s arguments: none. The page is about to draw another screen of the
/// sheet, and asks for a picture of what it shows now to be laid over it first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub(crate) struct ShellSheetCover {}

/// [`register_push`](COMMANDS)'s arguments: none. The page asks once the first sync is done:
/// iOS asks the person whether Scribant may notify them, and if so registers with Apple's push
/// service (decision 0144). It answers with a [`told::ShellPushRegistered`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub(crate) struct ShellRegisterPush {}

/// [`hold_swipe`](COMMANDS)'s arguments, sent as a touch comes down on the main page: whether it
/// is on a row that swipes, as a mailbox's rows do (decision 0146). While it is, the system's
/// swipe back from the middle of the page waits for the row's swipe, as in Apple's Mail; a swipe
/// from the screen's edge still goes back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub(crate) struct ShellHoldSwipe {
    pub held: bool,
}

/// [`set_undo`](COMMANDS)'s and [`detail_set_undo`](COMMANDS)'s arguments: whether the page has
/// something to undo and to redo, as its document editor keeps its own history that
/// `WebKit`'s undo does not see (decision 0149). A shake asks, as the system's own does, and the page is
/// told [`told::ShellEvent::Undo`] or [`told::ShellEvent::Redo`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellUndo {
    pub can_undo: bool,
    pub can_redo: bool,
    /// The words of the question a shake asks, in the page's language: "Undo", "Redo" and
    /// "Cancel".
    pub undo: String,
    pub redo: String,
    pub cancel: String,
}

impl ShellUndo {
    pub(crate) fn check(&self) -> Result<(), Refused> {
        for words in [&self.undo, &self.redo, &self.cancel] {
            title(words, false)?;
        }
        Ok(())
    }
}

/// The bars' tint: [`set_tint`](COMMANDS)'s arguments. The system's bars take a tint and not
/// a theme, so this is the theme's accent, with the two colours the shell draws itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellTint {
    /// `#rrggbb`.
    pub accent: String,
    /// The screen's ground, `#rrggbb`: the theme's colour for what is chosen, beside and under
    /// the list's panel in two columns (decision 0131).
    pub ground: String,
    /// The list's panel in two columns, `#rrggbb`: the theme's colour that contrasts with the
    /// ground.
    pub sidebar: String,
    /// Whether the page is in its dark mode: the bars are drawn light or dark with it, and not
    /// by the system's own setting, which the person's theme may differ from.
    pub dark: bool,
}

/// One action of the system's context menu (decision 0133), or with `items` a submenu of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellMenuItem {
    /// It comes back in [`told::ShellEvent::Menu`]. A submenu's is never chosen.
    pub id: String,
    pub title: String,
    pub symbol: Option<ShellSymbol>,
    /// Items with the same group stand together, with a line between groups.
    pub group: String,
    /// An action that deletes, or cannot be undone: the system draws it in red.
    pub danger: bool,
    pub enabled: bool,
    /// A submenu's items, which hold none of their own; none for an action.
    pub items: Vec<ShellMenuItem>,
}

/// One of the small items across the top of a context menu: a quick reaction, or the emoji
/// picker (decision 0133). It has an emoji or a symbol, never both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellStripItem {
    /// It comes back in [`told::ShellEvent::Menu`].
    pub id: String,
    /// What a screen reader reads: "React with 👍".
    pub title: String,
    /// Empty where there is a symbol.
    pub emoji: String,
    pub symbol: Option<ShellSymbol>,
    /// Whether the person has already chosen it: their own reaction, shown as on.
    pub chosen: bool,
}

/// [`menu`](COMMANDS)'s arguments: the context menu for what is under the person's finger,
/// before the system's long press has begun (decision 0133). The system shows it if the press
/// goes on to be a long one within `at`, lifting that part of the page. An empty menu, with no
/// strip and no items, takes it away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellMenu {
    /// Where what it is for stands on the page.
    pub at: told::ShellRect,
    pub strip: Vec<ShellStripItem>,
    pub items: Vec<ShellMenuItem>,
}

/// Where a part of the menu bar goes among the system's own menus (decision 0134). The system
/// keeps its Edit, View and Window menus; the page adds to its app menu and its File menu, and
/// puts menus of its own after View.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ShellMenuPlace {
    /// In the app menu, after the system's Settings.
    App,
    /// At the top of the File menu.
    File,
    /// A menu of its own, after View, in the order given.
    Own,
}

/// One command of the menu bar, or with `items` a submenu of them (decision 0134).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellCommandItem {
    /// It comes back in [`told::ShellEvent::Command`]. A submenu's is never chosen. Besides an
    /// id's letters, digits, `.`, `_` and `-`, it may hold `:`, as the Mac's menu ids do
    /// (`app:chat`).
    pub id: String,
    pub title: String,
    /// In the `aria-keyshortcuts` form the Mac's menu bar takes (`Shift+Meta+[`), and checked
    /// as it is there. Each is given once in the whole menu bar.
    pub shortcut: Option<String>,
    /// Commands with the same group stand together, with a line between groups.
    pub group: String,
    pub enabled: bool,
    /// Shown with a check mark, as the app in front is.
    pub checked: bool,
    /// It acts in the list column, as Go To does, opening from the Ask in the list's bar: chosen
    /// while the list is put away over what is chosen, the shell brings the list out first.
    pub in_list: bool,
    /// A submenu's commands, which hold none of their own; none for a command.
    pub items: Vec<ShellCommandItem>,
}

/// A part of the menu bar: a menu of the page's own, or what it adds to one of the system's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellMainMenuPart {
    pub place: ShellMenuPlace,
    /// A menu of its own's name in the bar; empty for one added to the system's.
    pub title: String,
    pub items: Vec<ShellCommandItem>,
}

/// [`main_menu`](COMMANDS)'s arguments: the page's part of the system's menu bar, and so of
/// the commands a keyboard reaches, which holding ⌘ lists (decision 0134). Given again whenever
/// it changes, it replaces what was given before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellMainMenu {
    pub parts: Vec<ShellMainMenuPart>,
}

/// One row of Go To: a place, a person or a search to go to (decision 0135).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellGoToRow {
    /// It comes back in [`told::ShellEvent::GoToChosen`].
    pub id: String,
    pub title: String,
    /// Where it is, as the person knows it ("Design", "#platform-dev"); empty for none.
    pub detail: String,
    pub symbol: ShellSymbol,
}

/// Rows of Go To that stand together, under a heading or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellGoToSection {
    /// Empty for none.
    pub title: String,
    pub rows: Vec<ShellGoToRow>,
}

/// [`go_to`](COMMANDS)'s arguments: Go To as the system draws it (decision 0135), in its own
/// search field and list, whose field takes the keys at once. The page finds what the words
/// match and gives it again as it changes; the system tells it the words as they are typed,
/// the row chosen, and that Go To was closed. Closed, it is given with `open` false.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellGoTo {
    pub open: bool,
    /// The words in the field, as the page holds them. The system shows them as Go To opens;
    /// after that the words are the person's, typed in the system's field and told back.
    pub text: String,
    /// The field's name, which the screen reader reads.
    pub label: String,
    /// What the empty field shows.
    pub placeholder: String,
    pub sections: Vec<ShellGoToSection>,
    /// The row Return opens until the person marks another: the top match.
    pub default_row: String,
    /// Whether more matches are on their way: the system shows that it is finding them.
    pub finding: bool,
}

/// [`scan`](COMMANDS)'s arguments: the system's camera at the whole screen, reading QR codes until
/// one holds an enrolment link (decision 0136), under the page's words. The camera is asked for
/// only now, as the person chooses to scan. It answers with a [`told::ShellScanned`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellScan {
    /// The screen's title.
    pub title: String,
    /// Where to hold the code, under the camera's picture.
    pub hint: String,
    /// The button that leaves the camera for the details by hand.
    pub by_hand: String,
}

impl ShellScan {
    /// Whether the system's side may be given this to show.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        title(&self.title, false)?;
        title(&self.hint, false)?;
        title(&self.by_hand, false)
    }
}

/// [`pick_photos`](COMMANDS)'s arguments: the system's photo picker, for photos and videos to
/// attach (decision 0142). It answers with a [`told::ShellPicked`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellPickPhotos {
    /// The most the person may choose: what room is left on the message.
    pub limit: u32,
}

impl ShellPickPhotos {
    /// Whether the system's side may be given this to show.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        if (1..=MAX_PICKED).contains(&self.limit) {
            Ok(())
        } else {
            Err(Refused::TooMany("photos"))
        }
    }
}

/// [`take_photo`](COMMANDS)'s arguments: the system's camera, for a photo to attach (decision
/// 0142). The camera is asked for only now. It answers with a [`told::ShellPicked`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellTakePhoto {
    /// The photo's name, without its extension, in the person's language.
    pub name: String,
}

impl ShellTakePhoto {
    /// Whether the system's side may be given this to name a file by.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        title(&self.name, false)?;
        if self.name.contains(['/', ':', '\\']) || self.name.starts_with('.') {
            return Err(Refused::Title);
        }
        Ok(())
    }
}

/// What the system tells the page. These are written by the system's side and only described
/// here: for the bridge's types, and for the tests that read the contract's examples as them.
mod told {
    #![cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "written in Swift; described here for the bridge's types and the tests"
        )
    )]

    use serde::{Deserialize, Serialize};
    use ts_rs::TS;

    /// A rectangle in the page's own points, from its top left corner.
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct ShellRect {
        pub x: f64,
        pub y: f64,
        pub width: f64,
        pub height: f64,
    }

    /// A part of the page's view the hardware takes: the fold, or a camera.
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct ShellRegion {
        pub kind: ShellRegionKind,
        /// Whether it is in force now: the fold is only while the phone is partly folded.
        pub active: bool,
        pub frame: ShellRect,
    }

    /// What a [`ShellRegion`] is.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) enum ShellRegionKind {
        /// The fold divides the view in two.
        Division,
        /// A camera covers part of it.
        Occlusion,
    }

    /// A size class, as the system gives it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) enum ShellSizeClass {
        Compact,
        Regular,
    }

    /// The edge the system's bars stand down, on the iPhone Duo closed or opened like a book.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) enum ShellBarEdge {
        /// The bars are along the top and the bottom.
        None,
        Leading,
        Trailing,
    }

    /// What the device is, for naming it to the person ("this iPhone"). Nothing is laid out by
    /// it: a layout follows the room there is (decision 0123).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) enum ShellDevice {
        Phone,
        Pad,
    }

    /// The page's surroundings. The safe areas are also in CSS's `env(safe-area-inset-*)`; the
    /// rest the page cannot learn itself.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct ShellGeometry {
        /// The page's view, in points.
        pub width: f64,
        pub height: f64,
        /// How far the system's bars and the hardware reach in from each edge.
        pub safe_top: f64,
        pub safe_right: f64,
        pub safe_bottom: f64,
        pub safe_left: f64,
        pub bar_edge: ShellBarEdge,
        pub horizontal: ShellSizeClass,
        pub vertical: ShellSizeClass,
        pub regions: Vec<ShellRegion>,
        pub device: ShellDevice,
        /// How many columns the room allows: two from 600 points wide and 500 tall, which the
        /// whole screen decides and not the page's own column. Upright the list slides over
        /// what is chosen, and on its side from 700 wide stands beside it; the page draws both
        /// alike (decisions 0128 and 0131).
        pub columns: u8,
    }

    /// What the system tells the page, over the channel the page gave [`watch`](COMMANDS).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
    #[serde(tag = "kind", rename_all = "camelCase")]
    pub(crate) enum ShellEvent {
        /// The person chose a tab: the page shows that app, and says so with `set_tabs`.
        Tab { id: String },
        /// The person chose an item of the bar or of its menu.
        Item { id: String },
        /// The page's surroundings, at first and whenever they change.
        Geometry { geometry: ShellGeometry },
        /// The person went back, by the back button or the edge swipe, and `depth` levels of
        /// the tab's stack are left: the page shows the one in front, and says so with
        /// `set_stack` (decision 0127).
        Back { tab: String, depth: u32 },
        /// A swipe back has begun, to a screen with no picture of its level: the page shows the
        /// level `depth` levels deep in front for now, without going back, so that the screen
        /// slides in drawn. `None` when the swipe is called off: the page shows what it did
        /// before. A swipe let go of goes back, with [`Back`](Self::Back) (Aaron, 2026-11-29).
        Peek { tab: String, depth: Option<u32> },
        /// The person chose an action of the context menu, or an item of its strip (decision
        /// 0133).
        Menu { id: String },
        /// The person chose a command of the menu bar, from the bar or by its shortcut
        /// (decision 0134).
        Command { id: String },
        /// The words in Go To's field, as the person typed them (decision 0135).
        GoToText { text: String },
        /// The person chose a row of Go To.
        GoToChosen { id: String },
        /// The person closed Go To without choosing.
        GoToClosed,
        /// The person shook the device and chose Undo: the page undoes its last change, as it
        /// said it could with `set_undo` (decision 0149).
        Undo,
        /// The person shook the device and chose Redo.
        Redo,
    }

    /// A photo or video the system's side has written for Rust to attach: its id, which names
    /// its folder in [`PICKED_FOLDER`](super::PICKED_FOLDER), and its name.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct ShellPickedFile {
        pub id: String,
        pub name: String,
    }

    /// How [`pick_photos`](super::COMMANDS) or [`take_photo`](super::COMMANDS) ended: its
    /// answer. The page gives the ids to `attach_picked` or `upload_picked`, never a path.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(
        tag = "kind",
        rename_all = "camelCase",
        rename_all_fields = "camelCase"
    )]
    pub(crate) enum ShellPicked {
        /// What the person chose or took.
        Files { files: Vec<ShellPickedFile> },
        /// The person closed the picker or the camera.
        Closed,
        /// There is no camera, or the person has not let the app use it.
        Unavailable,
    }

    /// How [`register_push`](super::COMMANDS) ended: its answer. The page gives the token to
    /// each account, or an empty one when the person has said no, so that nothing is pushed.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(
        tag = "kind",
        rename_all = "camelCase",
        rename_all_fields = "camelCase"
    )]
    pub(crate) enum ShellPushRegistered {
        /// Apple's token for this app on this phone, in lowercase hex, and the push
        /// environment the app is signed for: `production` or `development`.
        Token { token: String, environment: String },
        /// The person has not let Scribant notify them.
        Denied,
        /// iOS could not register: no network, or no push service in the simulator.
        Failed,
    }

    /// How [`scan`](super::COMMANDS) ended: its answer.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
    #[serde(
        tag = "kind",
        rename_all = "camelCase",
        rename_all_fields = "camelCase"
    )]
    pub(crate) enum ShellScanned {
        /// A QR code the camera read: the page reads it as a link, strictly, and the Swift
        /// side gives back only a code that starts as one.
        Code { text: String },
        /// The person chose the details by hand.
        ByHand,
        /// The person closed the camera.
        Closed,
        /// There is no camera, or the person has not let the app use it.
        Unavailable,
    }
}

#[cfg(test)]
pub(crate) use told::{
    ShellBarEdge, ShellEvent, ShellPicked, ShellPushRegistered, ShellRegionKind, ShellScanned,
};

/// Why the gate refused a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Not one of [`COMMANDS`].
    UnknownCommand,
    /// The arguments are not the command's type.
    Shape(String),
    /// More of something than the bars may hold.
    TooMany(&'static str),
    /// An id that is empty, too long, or not of letters, digits, `.`, `_` and `-`.
    Id,
    /// A title that is too long, or holds a control character.
    Title,
    /// Two tabs or two items with one id.
    Repeated,
    /// A stack with no levels, or a level's id twice.
    Levels,
    /// A tab that is none of the tabs in front.
    Front,
    /// A count beyond [`MAX_COUNT`].
    Count,
    /// A colour that is not `#rrggbb`.
    Colour,
    /// `watch` without the channel Tauri makes.
    Channel,
    /// A command from a window it is not for: the main window's from another, or the detail
    /// column's from another.
    Window,
    /// A stack's detail column starting past its levels.
    Detail,
    /// A rectangle with no area, or out of bounds.
    Rect,
    /// An item of a context menu's strip with no emoji and no symbol, or both, or an emoji too
    /// long.
    Strip,
    /// A submenu within a submenu.
    Submenu,
    /// A shortcut the menu bar cannot take, or one given twice.
    Shortcut,
    /// A menu of its own with no name, or one added to the system's with a name.
    Place,
    /// Go To's words too long or holding a control character, or its default no row of it.
    GoTo,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand => f.write_str("the shell has no such command"),
            Self::Shape(error) => write!(f, "not what the shell's command takes: {error}"),
            Self::TooMany(what) => write!(f, "too many {what}"),
            Self::Id => {
                f.write_str("an id is empty, too long, or not letters, digits, '.', '_' and '-'")
            }
            Self::Title => f.write_str("a title is too long or holds a control character"),
            Self::Repeated => f.write_str("two with one id"),
            Self::Levels => f.write_str("a stack needs a level, and each its own id"),
            Self::Front => f.write_str("the tab in front is not one of the tabs"),
            Self::Count => f.write_str("a count is too large"),
            Self::Colour => f.write_str("a colour is not #rrggbb"),
            Self::Channel => f.write_str("watch takes the channel to tell"),
            Self::Window => f.write_str("not a command this window may send"),
            Self::Detail => f.write_str("the detail column starts past the stack's levels"),
            Self::Rect => f.write_str("a rectangle has no area or is out of bounds"),
            Self::Strip => {
                f.write_str("an item of the strip needs an emoji or a symbol, and not both")
            }
            Self::Submenu => f.write_str("a submenu is within another"),
            Self::Shortcut => f.write_str("a shortcut the menu bar cannot take, or given twice"),
            Self::Place => {
                f.write_str("a menu of its own needs a name, and one added to the system's none")
            }
            Self::GoTo => {
                f.write_str("Go To's words are too long, or its default is none of its rows")
            }
        }
    }
}

fn id(text: &str) -> Result<(), Refused> {
    let fits = !text.is_empty()
        && text.len() <= MAX_ID
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if fits { Ok(()) } else { Err(Refused::Id) }
}

/// A command's id: an id that may also hold `:`, as the Mac's menu ids do.
fn command_id(text: &str) -> Result<(), Refused> {
    let fits = !text.is_empty()
        && text.len() <= MAX_ID
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'));
    if fits { Ok(()) } else { Err(Refused::Id) }
}

/// A title may be empty where its owner says so. It is counted in characters, and bounded in
/// bytes by that count, since a character is at most four.
fn title(text: &str, may_be_empty: bool) -> Result<(), Refused> {
    let fits = text.len() <= MAX_TITLE * 4
        && text.chars().count() <= MAX_TITLE
        && !text.chars().any(char::is_control)
        && (may_be_empty || !text.trim().is_empty());
    if fits { Ok(()) } else { Err(Refused::Title) }
}

fn tab(tab: &ShellTab) -> Result<(), Refused> {
    id(&tab.id)?;
    title(&tab.title, false)?;
    if tab.count.is_some_and(|count| count > MAX_COUNT) {
        return Err(Refused::Count);
    }
    Ok(())
}

impl ShellTabs {
    /// Whether the system's side may be given these tabs.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        if self.tabs.len() > MAX_TABS {
            return Err(Refused::TooMany("tabs"));
        }
        let mut seen = HashSet::new();
        for each in &self.tabs {
            tab(each)?;
            if !seen.insert(each.id.as_str()) {
                return Err(Refused::Repeated);
            }
        }
        match &self.front {
            Some(front) if !seen.contains(front.as_str()) => Err(Refused::Front),
            _ => Ok(()),
        }
    }
}

impl ShellLevel {
    fn check(&self) -> Result<(), Refused> {
        id(&self.id)?;
        title(&self.title, true)?;
        title(&self.subtitle, true)?;
        if self.items.len() > MAX_ITEMS {
            return Err(Refused::TooMany("items"));
        }
        // A submenu's items are counted as the menu's own.
        let entries: usize = self.overflow.iter().map(|i| 1 + i.items.len()).sum();
        if entries > MAX_OVERFLOW {
            return Err(Refused::TooMany("items in the menu"));
        }
        let mut seen = HashSet::new();
        for item in &self.items {
            id(&item.id)?;
            title(&item.title, false)?;
            if !item.group.is_empty() {
                id(&item.group)?;
            }
            if !seen.insert(item.id.as_str()) {
                return Err(Refused::Repeated);
            }
        }
        for item in &self.overflow {
            for entry in std::iter::once(item).chain(&item.items) {
                id(&entry.id)?;
                title(&entry.title, false)?;
                if !seen.insert(entry.id.as_str()) {
                    return Err(Refused::Repeated);
                }
            }
            if item.items.iter().any(|i| !i.items.is_empty())
                || (item.checked && !item.items.is_empty())
            {
                return Err(Refused::Submenu);
            }
        }
        Ok(())
    }
}

impl ShellStack {
    /// Whether the system's side may be given this stack.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        id(&self.tab)?;
        if self.levels.len() > MAX_LEVELS {
            return Err(Refused::TooMany("levels"));
        }
        if self.levels.is_empty() {
            return Err(Refused::Levels);
        }
        let mut seen = HashSet::new();
        for level in &self.levels {
            level.check()?;
            if !seen.insert(level.id.as_str()) {
                return Err(Refused::Levels);
            }
        }
        if self
            .detail
            .is_some_and(|detail| detail as usize > self.levels.len())
        {
            return Err(Refused::Detail);
        }
        title(&self.nothing, true)?;
        title(&self.sidebar, true)
    }
}

impl ShellDrawn {
    pub(crate) fn check(&self) -> Result<(), Refused> {
        id(&self.tab)?;
        if self.levels.len() > MAX_LEVELS {
            return Err(Refused::TooMany("levels"));
        }
        let mut seen = HashSet::new();
        for level in &self.levels {
            id(level)?;
            if !seen.insert(level.as_str()) {
                return Err(Refused::Levels);
            }
        }
        Ok(())
    }
}

impl ShellCover {
    pub(crate) fn check(&self) -> Result<(), Refused> {
        id(&self.tab)
    }
}

impl ShellTint {
    /// Whether each colour is `#rrggbb`.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        for colour in [&self.accent, &self.ground, &self.sidebar] {
            let hex = colour.strip_prefix('#').ok_or(Refused::Colour)?;
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Refused::Colour);
            }
        }
        Ok(())
    }
}

impl ShellMenuItem {
    /// Checks the item and any submenu's, counting each action and keeping each id once.
    fn check<'a>(
        &'a self,
        within: bool,
        actions: &mut usize,
        seen: &mut HashSet<&'a str>,
    ) -> Result<(), Refused> {
        id(&self.id)?;
        title(&self.title, false)?;
        if !self.group.is_empty() {
            id(&self.group)?;
        }
        if !seen.insert(self.id.as_str()) {
            return Err(Refused::Repeated);
        }
        *actions += 1;
        if *actions > MAX_MENU {
            return Err(Refused::TooMany("actions in the menu"));
        }
        if self.items.is_empty() {
            return Ok(());
        }
        if within {
            return Err(Refused::Submenu);
        }
        for item in &self.items {
            item.check(true, actions, seen)?;
        }
        Ok(())
    }
}

/// Whether `at` is a rectangle with an area, within bounds.
fn rect(at: told::ShellRect) -> Result<(), Refused> {
    let told::ShellRect {
        x,
        y,
        width,
        height,
    } = at;
    let within = |v: f64| v.is_finite() && v.abs() <= MAX_POINTS;
    if !(within(x) && within(y) && within(width) && within(height)) || width <= 0.0 || height <= 0.0
    {
        return Err(Refused::Rect);
    }
    Ok(())
}

/// [`share_file`](COMMANDS)'s and [`detail_share_file`](COMMANDS)'s arguments: the system's
/// share sheet, for the plain copy of a file Rust wrote in [`SHARED_FOLDER`] under `id`, to
/// open in another app or send (decision 0150). On the iPad it points at `at`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShellShareFile {
    /// The copy's folder: a UUID, written as Rust writes it, so that it names one folder there
    /// and nothing else.
    pub id: String,
    /// Where what was pressed stands on the page.
    pub at: told::ShellRect,
}

impl ShellShareFile {
    /// Whether the system's side may be given this to show.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        match uuid::Uuid::parse_str(&self.id) {
            Ok(id) if id.hyphenated().to_string() == self.id => {}
            _ => return Err(Refused::Id),
        }
        rect(self.at)
    }
}

impl ShellMenu {
    /// Whether the system's side may be given this menu.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        rect(self.at)?;
        if self.strip.len() > MAX_STRIP {
            return Err(Refused::TooMany("items in the strip"));
        }
        let mut seen = HashSet::new();
        for item in &self.strip {
            id(&item.id)?;
            title(&item.title, false)?;
            let emoji = !item.emoji.is_empty();
            if emoji == item.symbol.is_some()
                || item.emoji.len() > MAX_EMOJI
                || item
                    .emoji
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(Refused::Strip);
            }
            if !seen.insert(item.id.as_str()) {
                return Err(Refused::Repeated);
            }
        }
        let mut actions = 0;
        for item in &self.items {
            item.check(false, &mut actions, &mut seen)?;
        }
        Ok(())
    }
}

impl ShellCommandItem {
    /// Checks the command and any submenu's, counting each and keeping each id and shortcut once.
    fn check<'a>(
        &'a self,
        within: bool,
        commands: &mut usize,
        ids: &mut HashSet<&'a str>,
        shortcuts: &mut HashSet<&'a str>,
    ) -> Result<(), Refused> {
        command_id(&self.id)?;
        title(&self.title, false)?;
        if !self.group.is_empty() {
            id(&self.group)?;
        }
        if !ids.insert(self.id.as_str()) {
            return Err(Refused::Repeated);
        }
        *commands += 1;
        if *commands > MAX_COMMANDS {
            return Err(Refused::TooMany("commands in the menu bar"));
        }
        if let Some(shortcut) = &self.shortcut {
            crate::menu::check_shortcut(shortcut).map_err(|_| Refused::Shortcut)?;
            if !shortcuts.insert(shortcut.as_str()) {
                return Err(Refused::Shortcut);
            }
        }
        if self.items.is_empty() {
            return Ok(());
        }
        // A submenu is chosen by its items, not by a shortcut of its own.
        if within || self.shortcut.is_some() {
            return Err(Refused::Submenu);
        }
        for item in &self.items {
            item.check(true, commands, ids, shortcuts)?;
        }
        Ok(())
    }
}

impl ShellMainMenu {
    /// Whether the system's side may be given this menu bar.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        if self.parts.len() > MAX_MAIN_MENUS {
            return Err(Refused::TooMany("menus in the menu bar"));
        }
        let (mut commands, mut ids, mut shortcuts) = (0, HashSet::new(), HashSet::new());
        for part in &self.parts {
            let own = part.place == ShellMenuPlace::Own;
            if own {
                title(&part.title, false)?;
            } else if !part.title.is_empty() {
                return Err(Refused::Place);
            }
            for item in &part.items {
                item.check(false, &mut commands, &mut ids, &mut shortcuts)?;
            }
        }
        Ok(())
    }
}

impl ShellGoTo {
    /// Whether the system's side may be given Go To as this.
    pub(crate) fn check(&self) -> Result<(), Refused> {
        let words = self.text.len() <= MAX_GO_TO_TEXT * 4
            && self.text.chars().count() <= MAX_GO_TO_TEXT
            && !self.text.chars().any(char::is_control);
        if !words {
            return Err(Refused::GoTo);
        }
        title(&self.label, false)?;
        title(&self.placeholder, true)?;
        if self.sections.len() > MAX_GO_TO_SECTIONS {
            return Err(Refused::TooMany("sections in Go To"));
        }
        if self
            .sections
            .iter()
            .map(|section| section.rows.len())
            .sum::<usize>()
            > MAX_GO_TO_ROWS
        {
            return Err(Refused::TooMany("rows in Go To"));
        }
        let mut ids = HashSet::new();
        for section in &self.sections {
            title(&section.title, true)?;
            for row in &section.rows {
                command_id(&row.id)?;
                title(&row.title, false)?;
                title(&row.detail, true)?;
                if !ids.insert(row.id.as_str()) {
                    return Err(Refused::Repeated);
                }
            }
        }
        // Open, Return has a row to open: the last row searches everything, so there is one.
        if self.open && !ids.contains(self.default_row.as_str()) {
            return Err(Refused::GoTo);
        }
        if !self.open && !self.default_row.is_empty() && !ids.contains(self.default_row.as_str()) {
            return Err(Refused::GoTo);
        }
        Ok(())
    }
}

/// `watch`'s arguments: the channel Tauri made for the page, as Tauri writes one.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Watch {
    events: String,
}

impl Watch {
    fn check(&self) -> Result<(), Refused> {
        let number = self
            .events
            .strip_prefix("__CHANNEL__:")
            .ok_or(Refused::Channel)?;
        if !number.is_empty() && number.len() <= 10 && number.bytes().all(|b| b.is_ascii_digit()) {
            Ok(())
        } else {
            Err(Refused::Channel)
        }
    }
}

/// Reads a command's arguments as its type, and refuses a field the type does not have, at any
/// depth: what was read, written again, must hold every field that was given.
fn read<T: serde::de::DeserializeOwned + Serialize>(
    arguments: &serde_json::Value,
) -> Result<T, Refused> {
    let read = T::deserialize(arguments).map_err(|error| Refused::Shape(error.to_string()))?;
    let kept = serde_json::to_value(&read).map_err(|error| Refused::Shape(error.to_string()))?;
    if nothing_dropped(arguments, &kept) {
        Ok(read)
    } else {
        Err(Refused::Shape("a field the shell does not know".to_owned()))
    }
}

/// Whether every field of `given` is in `kept`, all the way down.
fn nothing_dropped(given: &serde_json::Value, kept: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (given, kept) {
        (Value::Object(given), Value::Object(kept)) => given.iter().all(|(name, value)| {
            kept.get(name)
                .is_some_and(|kept| nothing_dropped(value, kept))
        }),
        (Value::Array(given), Value::Array(kept)) => {
            given.len() == kept.len()
                && given
                    .iter()
                    .zip(kept)
                    .all(|(given, kept)| nothing_dropped(given, kept))
        }
        _ => true,
    }
}

/// Whether `command` with `arguments`, as the page sent them, may go on to the system's side.
pub(crate) fn check(command: &str, arguments: &serde_json::Value) -> Result<(), Refused> {
    if !COMMANDS.contains(&command) {
        return Err(Refused::UnknownCommand);
    }
    match command {
        SET_TABS => read::<ShellTabs>(arguments)?.check(),
        SET_STACK => read::<ShellStack>(arguments)?.check(),
        COVER | DETAIL_COVER => read::<ShellCover>(arguments)?.check(),
        SET_TINT => read::<ShellTint>(arguments)?.check(),
        WATCH | DETAIL_WATCH | SHEET_WATCH => read::<Watch>(arguments)?.check(),
        DETAIL_DRAWN => read::<ShellDrawn>(arguments)?.check(),
        MENU | DETAIL_MENU => read::<ShellMenu>(arguments)?.check(),
        SHARE_FILE | DETAIL_SHARE_FILE => read::<ShellShareFile>(arguments)?.check(),
        MAIN_MENU => read::<ShellMainMenu>(arguments)?.check(),
        GO_TO => read::<ShellGoTo>(arguments)?.check(),
        SCAN => read::<ShellScan>(arguments)?.check(),
        SHEET_STACK => read::<ShellSheetStack>(arguments)?.check(),
        SHEET_COVER => read::<ShellSheetCover>(arguments).map(|_| ()),
        PICK_PHOTOS => read::<ShellPickPhotos>(arguments)?.check(),
        TAKE_PHOTO => read::<ShellTakePhoto>(arguments)?.check(),
        REGISTER_PUSH => read::<ShellRegisterPush>(arguments).map(|_| ()),
        HOLD_SWIPE => read::<ShellHoldSwipe>(arguments).map(|_| ()),
        SET_UNDO | DETAIL_SET_UNDO => read::<ShellUndo>(arguments)?.check(),
        _ => Err(Refused::UnknownCommand),
    }
}

/// Whether `window` may send `command`: the `detail_` commands are the detail column's page's
/// alone, the `sheet_` ones the Settings sheet's, and the rest the main window's alone. So the detail page cannot take over the tab bar
/// or the main page's watch, and neither page can speak for the other (decision 0128).
pub(crate) fn check_from(
    window: &str,
    command: &str,
    arguments: &serde_json::Value,
) -> Result<(), Refused> {
    check(command, arguments)?;
    // Either column's composer attaches photos (decision 0142).
    if matches!(command, PICK_PHOTOS | TAKE_PHOTO) {
        return if window == MAIN || window == DETAIL {
            Ok(())
        } else {
            Err(Refused::Window)
        };
    }
    let wanted = if command.starts_with("detail_") {
        DETAIL
    } else if command.starts_with("sheet_") {
        SETTINGS
    } else {
        MAIN
    };
    if window == wanted {
        Ok(())
    } else {
        Err(Refused::Window)
    }
}

/// The plugin's part in Rust: the gate every one of the page's commands passes.
///
/// Tauri asks a plugin's handler first, and where it says it has not handled a command, gives
/// the command to the plugin's Swift side under the same name. So the gate refuses what does
/// not fit and otherwise handles nothing. The system's side registers itself as the app starts.
pub(crate) fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new(PLUGIN)
        .invoke_handler(|invoke| {
            let window = invoke.message.webview_ref().label().to_owned();
            let checked = match invoke.message.payload() {
                tauri::ipc::InvokeBody::Json(arguments) => {
                    check_from(&window, invoke.message.command(), arguments)
                }
                tauri::ipc::InvokeBody::Raw(_) => Err(Refused::Shape("raw bytes".to_owned())),
            };
            // Once the main page watches the shell, the detail column gets its page.
            #[cfg(target_os = "ios")]
            if checked.is_ok() && invoke.message.command() == WATCH {
                use tauri::Manager as _;
                detail_window(invoke.message.webview_ref().app_handle());
            }
            match checked {
                // The Mac has no such shell: its bar is the page's own.
                Ok(()) if cfg!(desktop) => {
                    invoke
                        .resolver
                        .reject("the system's shell is on iOS and iPadOS only");
                    true
                }
                Ok(()) => false,
                Err(refused) => {
                    tracing::warn!(command = invoke.message.command(), %refused, "the shell refused a command of the page's");
                    invoke.resolver.reject(refused.to_string());
                    true
                }
            }
        })
        .build()
}

/// Makes the detail column's window, once (decision 0128): the app's page again, told by its
/// address that it is the detail column's. Tauri gives it a window of its own, which the shell's
/// Swift side hides as it takes the web view into the column.
#[cfg(target_os = "ios")]
fn detail_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager as _;
    if app.get_webview_window(DETAIL).is_some() {
        return;
    }
    let app = app.clone();
    // Not inside the command's handler: a window is made on the main thread, which the handler
    // may be holding.
    tauri::async_runtime::spawn(async move {
        if app.get_webview_window(DETAIL).is_some() {
            return;
        }
        let made = tauri::WebviewWindowBuilder::new(
            &app,
            DETAIL,
            tauri::WebviewUrl::App("index.html#detail".into()),
        )
        .build();
        if let Err(error) = made {
            tracing::warn!(%error, "the detail column's page could not be made");
        }
    });
}

/// What the page is running on, for the one choice it makes by it: whose shell to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Platform {
    /// The page draws the app bar (spec 9.6).
    Mac,
    /// The system draws the tab bar and the navigation bar (decision 0125).
    Ios,
}

impl Platform {
    /// This build's.
    pub(crate) const fn current() -> Self {
        if cfg!(target_os = "ios") {
            Self::Ios
        } else {
            Self::Mac
        }
    }
}

/// One of the plugin's commands as `@scribant/bridge` offers it to the page.
#[cfg(test)]
fn command(
    function: &'static str,
    name: &'static str,
    docs: &'static str,
    takes: crate::bridge::Takes,
) -> crate::bridge::PluginCommand {
    crate::bridge::PluginCommand {
        function,
        plugin: PLUGIN,
        name,
        docs,
        takes,
        returns: None,
    }
}

/// The plugin's commands as `@scribant/bridge` offers them to the page.
#[cfg(test)]
pub(crate) fn bridge_commands() -> Vec<crate::bridge::PluginCommand> {
    use crate::bridge::{Takes, Ty};

    vec![
        command(
            "shellSetTabs",
            SET_TABS,
            " Tells iOS's own tab bar its tabs, what is unread in each, and which is in front.\n \
                   With no tabs there is no bar. Refused on the Mac, whose bar the page draws.",
            Takes::Arguments("tabs", Ty::of::<ShellTabs>()),
        ),
        command(
            "shellSetStack",
            SET_STACK,
            " Tells iOS's own navigation stack one tab's levels, each a screen with its title,\n \
                   items and menu. The system pushes and pops to match, and puts the page in the\n \
                   screen in front.",
            Takes::Arguments("stack", Ty::of::<ShellStack>()),
        ),
        command(
            "shellCover",
            COVER,
            " Asks iOS's shell to lay a picture of what the page shows over it, before the page\n \
                   shows another level of the tab's stack. Answers once the picture is in place.",
            Takes::Arguments("cover", Ty::of::<ShellCover>()),
        ),
        command(
            "shellSetTint",
            SET_TINT,
            " Gives iOS's own bars the theme's accent as their tint, and the page's light or\n \
                   dark.",
            Takes::Arguments("tint", Ty::of::<ShellTint>()),
        ),
        command(
            "shellWatch",
            WATCH,
            " Calls `handler` with what iOS's shell tells the page: a tab or an item chosen, and\n \
                   the page's surroundings, at once and whenever they change. One watcher at a\n \
                   time: a later call takes over from an earlier one.",
            Takes::Events(Ty::of::<ShellEvent>()),
        ),
        command(
            "shellDetailWatch",
            DETAIL_WATCH,
            " For the detail column's page (decision 0128): calls `handler` with its column's\n \
                   surroundings, at once and whenever they change.",
            Takes::Events(Ty::of::<ShellEvent>()),
        ),
        command(
            "shellDetailCover",
            DETAIL_COVER,
            " For the detail column's page: asks for a picture of what it shows to be laid over\n \
                   it, before it shows another level. Answers once the picture is in place.",
            Takes::Arguments("cover", Ty::of::<ShellCover>()),
        ),
        command(
            "shellDetailDrawn",
            DETAIL_DRAWN,
            " For the detail column's page: says which of a tab's levels it has drawn, so that\n \
                   the column shows them.",
            Takes::Arguments("drawn", Ty::of::<ShellDrawn>()),
        ),
        command(
            "shellMenu",
            MENU,
            " Gives iOS's own context menu what is under the person's finger, as the press\n \
                   begins: if it goes on to be a long press there, the system lifts that part of\n \
                   the page and shows the menu, and tells the page what was chosen. An empty menu\n \
                   takes it away (decision 0133).",
            Takes::Arguments("menu", Ty::of::<ShellMenu>()),
        ),
        command(
            "shellDetailMenu",
            DETAIL_MENU,
            " For the detail column's page: gives iOS's own context menu what is under the\n \
                   person's finger there.",
            Takes::Arguments("menu", Ty::of::<ShellMenu>()),
        ),
        command(
            "shellMainMenu",
            MAIN_MENU,
            " Gives the system's menu bar the page's menus and commands, with their shortcuts,\n \
                   which a keyboard reaches and holding ⌘ lists. Given again whenever they change,\n \
                   it replaces what was given before; the system tells the page what was chosen\n \
                   (decision 0134).",
            Takes::Arguments("menu", Ty::of::<ShellMainMenu>()),
        ),
        command(
            "shellGoTo",
            GO_TO,
            " Shows Go To in the system's own search field and list, whose field takes the keys\n \
                   at once, or closes it. Given again as what the words match changes; the system\n \
                   tells the page the words typed, the row chosen, and that it was closed\n \
                   (decision 0135).",
            Takes::Arguments("goTo", Ty::of::<ShellGoTo>()),
        ),
    ]
    .into_iter()
    .chain(undo_commands())
    .chain(share_commands())
    .chain(sheet_and_camera_commands())
    .collect()
}

/// The system's share sheet's commands, one for each page (decision 0150).
#[cfg(test)]
fn share_commands() -> Vec<crate::bridge::PluginCommand> {
    use crate::bridge::{Takes, Ty};

    vec![
        command(
            "shellShareFile",
            SHARE_FILE,
            " Shows the system's share sheet for the plain copy `shareCopy` wrote, to open in\n \
                   another app or send, pointing at `at` on the iPad (decision 0150). The copy\n \
                   is removed once the sheet is closed.",
            Takes::Arguments("share", Ty::of::<ShellShareFile>()),
        ),
        command(
            "shellDetailShareFile",
            DETAIL_SHARE_FILE,
            " For the detail column's page: shows the system's share sheet for a plain copy.",
            Takes::Arguments("share", Ty::of::<ShellShareFile>()),
        ),
    ]
}

/// The system's undo's commands, one for each page (decision 0149).
#[cfg(test)]
fn undo_commands() -> Vec<crate::bridge::PluginCommand> {
    use crate::bridge::{Takes, Ty};

    vec![
        command(
            "shellSetUndo",
            SET_UNDO,
            " Tells the system whether the page has something to undo and to redo, and the\n \
                   words to ask with, so that a shake asks as the system's own does and the page\n \
                   is told the answer (decision 0149).",
            Takes::Arguments("undo", Ty::of::<ShellUndo>()),
        ),
        command(
            "shellDetailSetUndo",
            DETAIL_SET_UNDO,
            " For the detail column's page: tells the system whether it has something to undo\n \
                   and to redo.",
            Takes::Arguments("undo", Ty::of::<ShellUndo>()),
        ),
    ]
}

/// The Settings sheet's commands (decision 0137), the camera's (decision 0136), push's (decision
/// 0144) and the swipe's hold (decision 0146).
#[cfg(test)]
fn sheet_and_camera_commands() -> Vec<crate::bridge::PluginCommand> {
    use crate::bridge::{Takes, Ty};

    vec![
        command(
            "shellHoldSwipe",
            HOLD_SWIPE,
            " Says, as a touch comes down, whether it is on a row that swipes: while it is, the\n \
                   system's swipe back from the middle of the page waits for the row's own swipe\n \
                   (decision 0146).",
            Takes::Arguments("hold", Ty::of::<ShellHoldSwipe>()),
        ),
        command(
            "shellSheetWatch",
            SHEET_WATCH,
            " For the Settings sheet's page (decision 0137): calls `handler` when the person goes\n \
                   back a screen in the sheet, by its back button or the edge swipe.",
            Takes::Events(Ty::of::<ShellEvent>()),
        ),
        command(
            "shellSheetStack",
            SHEET_STACK,
            " Tells the Settings sheet its screens, its list of sections first: the system pushes\n \
                   and pops to match, and puts the page in the screen in front.",
            Takes::Arguments("stack", Ty::of::<ShellSheetStack>()),
        ),
        command(
            "shellSheetCover",
            SHEET_COVER,
            " Asks the Settings sheet to lay a picture of what its page shows over it, before the\n \
                   page draws another screen. Answers once the picture is in place.",
            Takes::Arguments("cover", Ty::of::<ShellSheetCover>()),
        ),
        crate::bridge::PluginCommand {
            returns: Some(Ty::of::<ShellPushRegistered>()),
            ..command(
                "shellRegisterPush",
                REGISTER_PUSH,
                " Asks iOS whether Scribant may notify the person, the first time, and registers\n \
                       with Apple's push service: answers with the token and the environment the\n \
                       app is signed for, or how it ended (decision 0144).",
                Takes::Arguments("register", Ty::of::<ShellRegisterPush>()),
            )
        },
        crate::bridge::PluginCommand {
            returns: Some(Ty::of::<ShellScanned>()),
            ..command(
                "shellScan",
                SCAN,
                " Shows the system's camera at the whole screen, reading QR codes, and answers with\n \
                       the first that starts as an enrolment link, or how the person left it. The\n \
                       camera is asked for only now (decision 0136).",
                Takes::Arguments("scan", Ty::of::<ShellScan>()),
            )
        },
        crate::bridge::PluginCommand {
            returns: Some(Ty::of::<ShellPicked>()),
            ..command(
                "shellPickPhotos",
                PICK_PHOTOS,
                " Shows the system's photo picker, and answers with the photos and videos the\n \
                       person chose, written for `attach_picked`, or how they left it (decision 0142).",
                Takes::Arguments("pick", Ty::of::<ShellPickPhotos>()),
            )
        },
        crate::bridge::PluginCommand {
            returns: Some(Ty::of::<ShellPicked>()),
            ..command(
                "shellTakePhoto",
                TAKE_PHOTO,
                " Shows the system's camera, and answers with the photo taken, written for\n \
                       `attach_picked`, or how the person left it. The camera is asked for only\n \
                       now (decision 0142).",
                Takes::Arguments("photo", Ty::of::<ShellTakePhoto>()),
            )
        },
    ]
}

#[cfg(test)]
mod tests;
