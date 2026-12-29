# 0047: The Mac menu bar, its shortcuts, and the Settings window

- **Date:** 2026-11-15
- **Status:** Decided. Aaron chose the Settings window and the shortcuts. He left the technical choices to Claude.
- **Spec sections:** 9.2, 9.6

## Question

Phase 1 step 12 asks for "the Mac menu bar and keyboard shortcuts". Spec 9.2 asks Coldline to follow Apple's Human Interface Guidelines: native menus and keyboard shortcuts, and on macOS "a full menu bar". The spec does not say:

- which menus there are, and what is in them;
- which shortcuts the shell uses;
- where Settings… goes;
- how menus built in Rust get words from Fluent, which is in the UI.

## Decision

### Settings… opens a Settings window (Aaron)

Coldline ▸ Settings… (⌘,) opens a separate Settings window.

- **Layout.** Its sections are in a sidebar, as in Mac settings windows. Appearance is the only section until Chat brings notification settings.
- **Title.** The window is titled with the section it shows.
- **One window.** Choosing Settings… again brings the open window forward.
- **The appearance settings** (decision 0046) are shown in the Appearance section, not in the sheet the mockup shows.
- **Keyboard and assistive technology.** The sidebar is a vertical tab list: the arrow keys move between sections, and Tab moves into the section.
- **Narrow windows.** Where the window is too narrow for a sidebar, the sections run along the top.
- **Pages.** The window is a page of its own (`settings.html`), built beside the main window's.
- **Theme.** It applies the appearance the same way as the main window. It follows changes made in any window through the core's `appearance` change.

### The shortcuts are Safari's, for tabs (Aaron)

| Shortcut | Does |
| --- | --- |
| ⌘1 to ⌘9 | Go to the first to ninth app in the bar |
| ⇧⌘[ and ⇧⌘] | Go to the open app before or after the focused one, wrapping round |
| ⌘W | Close the focused app, or the window when none is open |
| ⌥⌘1 and ⌥⌘2 | Choose Focus or Split |
| ⌃⌘1 to ⌃⌘9 | Switch to the first to ninth org |
| ⌘, | Open Settings |

The standard items keep macOS's own shortcuts: ⌘H, ⌥⌘H, ⌘Q, ⌘Z, ⇧⌘Z, ⌘X, ⌘C, ⌘V, ⌘A, ⌘M and ⌃⌘F.

⌘K, the Ask box, arrives with the quick switcher in step 17 (decision 0044).

### The menus

| Menu | Items |
| --- | --- |
| Coldline | About Coldline; Settings…; Services; Hide Coldline, Hide Others, Show All; Quit Coldline |
| File | Add Organisation…; Organisations ▸, each org checked if current, with ⌃⌘ digits; Close *App* or Close Window |
| Edit | Undo, Redo; Cut, Copy, Paste, Select All |
| View | Focus and Split, the current one checked; Enter Full Screen |
| Apps | Each app in bar order, the focused one checked, with ⌘ digits; Previous App, Next App |
| Window | Minimize, Zoom; Bring All to Front; then the open windows, which macOS adds |

- **Disabled items.** With no apps installed, the Apps menu shows "No Apps Installed", disabled. Previous App and Next App are disabled until two apps are open.
- **No Help menu.** There is no Help menu until there is help to show. An empty one would be a stub.
- **No Close Window item.** The standard Close Window item is left out, because its ⌘W is Coldline's own Close. Close shuts the focused app first, as ⌘W closes a tab in Safari.
- **Closing the main window quits.** Coldline has one main window, so closing it quits the app, as other single-window Mac apps do. Otherwise the Settings window could be left alone, with no window for the menus to act on.

### The UI describes the menu bar; the Rust shell builds it

The menus need Fluent's words, which live in the UI. They also show the UI's state: the open apps, the layout and the orgs. So the UI describes the whole bar and sends it to the Rust shell, which builds the native menu from it.

**How the UI describes the bar:**

- The description goes through the bridge command `setMenu`. Only the main window may set the menu bar.
- The UI describes the bar again whenever what it shows changes, and sends it only when it differs.
- Each entry is one of four kinds:
  - an item, with an id, a label, an optional shortcut, an enabled flag and an optional check mark;
  - a separator;
  - a submenu;
  - a standard item that macOS acts on itself, such as Copy or Quit, under the UI's label.
- Shortcuts are written in the same `aria-keyshortcuts` form the components show, such as `Shift+Meta+[`.

**What the shell checks before building the bar:**

- Labels and ids are plain text, at most 200 characters, and no id is given twice.
- Every shortcut is readable and given once. A shortcut is one or more modifiers, each given once, then a capital letter, a digit or one of `` ` \ [ ] , = - . ' ; / ``.
- No menu holds more than 100 entries, and no submenu is more than three deep.

The native menu silently ignores a shortcut it cannot read. Refusing the whole bar makes a typo fail loudly instead.

**What happens when an item is chosen:**

- Choosing an item sends its id back as a `menu` event, which the main window acts on.
- The exception is Close in the Settings window: the shell closes that window itself.
- The commands `openSettings`, `setTitle` and `closeWindow` act on windows. A command takes the window that called it, which Tauri passes and the bridge does not show.

### Tests

- **Rust.** Tests cover reading shortcuts and refusing a bar with a repeated id or shortcut, a label that is not plain text, or nesting too deep.
- **App.** Tests describe the bar from sample state: menu order, app and org numbering, the check marks, the Close label and disabled stepping. They also check that every id the bar gives is read back as its action.
- **Components.** `SettingsWindow` has stories.
- **By hand.** The native result was checked with macOS's accessibility API in a running build:
  - every menu, label and shortcut;
  - Settings… opening the window titled Appearance;
  - ⌘W closing it;
  - ⌘W in the main window quitting.

## Consequences

- The iPad's menu, built through `UIMenuBuilder` when its keyboard is attached, takes the same description in Phase 3.
- Each app adds its own menu items, such as Chat's "New Message", by adding to the description as it is built.
- A Help menu comes with the help it opens.
