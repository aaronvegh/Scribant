# 0126: The iOS shell: its plugin, its contract, and the system's tab bar

- **Date:** 2026-11-25
- **Status:** Decided by Claude, as delegated. The design is Aaron's, from [0125](0125-ios-chrome-spike.md): the system's own tab bar and navigation bar, the tab bar left in place on a pushed screen, and the same on the iPad. Two things below are his to confirm: where Ask is, which the system's limit of five tabs changed from his mockups, and how the Swift side is registered.
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5, its first part
- **Builds on:** [0006](0006-ios-app-shell.md), [0017](0017-client-core-and-mac-app.md), [0121](0121-the-ios-app.md), [0123](0123-the-iphone-duo.md), [0124](0124-the-iphones-tab-bar.md), [0125](0125-ios-chrome-spike.md)

## Question

0125 decided that on iOS and iPadOS the navigation at the top level is the system's, and that a Swift plugin builds it round our pages. Step 5 builds that in parts. This is the first: the plugin, the contract between the page and the system, and the system's tab bar, with the one web view the app has today. Where does the plugin live, what exactly crosses between the page and the system, how is that boundary held, and where does Ask go?

## Decision

### Where the plugin lives

**In the app, with no new crate.** Spec 6.1 adds a crate when its phase needs one, and nothing but the app uses this.

- **Swift:** `apps/client/src-tauri/ios`, a Swift package named `ColdlineShell`. The app's build script builds it for iOS and links it into the app's library, the way a Tauri plugin's build links its own Swift (`tauri-utils`, already in the tree).
- **The part with no screen is a package of its own,** `ios/Model`: what the messages are, a badge's text, a tint's colour, how a bar's items group. A Mac tests it with `swift test`, in CI, with no simulator and no iOS SDK.
- **Rust:** `apps/client/src-tauri/src/shell.rs`: the contract's types, and the gate.

### How the Swift side is registered: without `unsafe`

Tauri's own way to register an iOS plugin is from Rust, through `tauri::ios_plugin_binding!`. That macro declares an `unsafe fn` in the crate that uses it, which the workspace's lints refuse and CLAUDE.md allows only with a written reason and Aaron's agreement.

**The shell registers itself from Swift instead.** The app's `main` (`gen/apple/Sources/coldline-app/main.mm`) calls `coldline_shell_register()` before it starts Tauri. That function, in Swift, hands the plugin to Tauri's own `registerPlugin`, the same function Rust's macro reaches. Tauri then gives the plugin each web view it makes (`load(webview:)`), as it does any plugin.

- **No `unsafe` in our Rust.** The call across languages is made where it is ordinary: from Objective-C++ to Swift.
- **The cost:** Rust holds no handle to the plugin, so Rust cannot call Swift. It does not need to: the page calls, and Rust stands in the way (below).
- **The other way** is one line of Rust under `#[allow(unsafe_code)]`, as every published Tauri plugin has. It would let Rust call Swift, which nothing needs yet. **If Aaron prefers Tauri's documented way, it is that line and its reason; nothing else changes.**

### The contract

**What the page tells the system** is four commands of a plugin named `coldline-shell`:

| Command | Says |
|---|---|
| `set_tabs` | The tabs, each with an id, a title, a symbol and a count; and which is in front. No tabs means no bar. |
| `set_bar` | One tab's navigation bar: a title; items, each with an id, a title, a symbol, an end of the bar, a group, a priority, and whether it is pinned and enabled; items for the "…" menu; and whether the screen is for a task. |
| `set_tint` | The theme's accent, as `#rrggbb`, and whether the page is dark. The system's bars take a tint, not a theme, and are drawn light or dark with the page. |
| `watch` | A channel on which the system tells the page things. |

**What the system tells the page,** on that channel:

- A tab was chosen. The page shows that app, and says so with `set_tabs`.
- An item of the bar, or of its menu, was chosen.
- The page's surroundings, at once and whenever they change: its size, the safe areas, which edge the bars stand on, the size classes, the fold and the cameras with whether each is in force, and whether the device is a phone or a pad. The device's kind is for naming it to the person; nothing is laid out by it (0123).

A bar is described for a tab by its id, so a description that arrives as the person changes tab cannot land on the wrong one. This is also what "what opens a screen carries that screen's bar" (0125) needs when screens are pushed.

**It is typed on all three sides from one place.** The types are Rust's (`shell.rs`), and `@coldline/bridge` is generated from them as the rest of the bridge is (0017): `shellSetTabs`, `shellSetBar`, `shellSetTint`, `shellWatch`, and `platform`, by which the page learns whose shell it stands in. Swift's types are written by hand. **`ios/Contract` holds examples of every message,** accepted and refused, and three sets of tests read them: Rust's gate, Swift's reading and writing, and the page's adapter is typed by the bridge. A change to the contract that one side misses fails a test.

### The gate

**Every command the page sends is checked in Rust before it reaches Swift.** Tauri asks a plugin's Rust handler first, and passes on to the plugin's Swift side only what that handler does not handle. So the Rust part of the plugin is a handler that handles nothing: it reads each command as its type, refuses what does not fit, and lets the rest through unchanged.

- **Only the four commands.** Tauri turns a plugin command's name into a selector on the plugin's object. A name the gate does not know is refused, so the page cannot name a selector. The capability `ios-shell` allows the same four, for the main window alone.
- **Symbols from a short list.** An SF Symbol is named from an enum in Rust, which is the bridge's `ShellSymbol`. A symbol not on it does not compile in the page and does not pass the gate. A symbol is added there when a tab or an item first needs it.
- **Bounds:** at most 12 tabs, 12 items and 24 menu items; an id of 1 to 64 letters, digits, `.`, `_` and `-`; a title of at most 120 characters with no control character; a count up to 999,999; ids not repeated; the tab in front one of the tabs; a colour `#rrggbb`.
- **No field the type lacks,** at any depth.

**The threat.** The page is our own code, but it shows what other people wrote. A page led astray could already call any command of the core's; through this boundary it could at worst rename tabs within those bounds. It cannot make UIKit lay out a thousand tabs, load an image by path, or perform a selector.

**How it is tested.** The gate is a pure function. Example tests read `ios/Contract`. Property tests give it arbitrary JSON under arbitrary names, and tabs with one field damaged: it never panics, and whatever it lets through is within every bound. This is a property test and not a fuzz target: the input is not from the network, and the app crate has no fuzz crate of its own.

**The page keeps within the bounds itself.** A refused bar is a bar not drawn, so the page's adapter cuts a long title to fit and leaves out what has no name, before it sends.

### The containers

- **Before anyone is signed in there is no tab bar.** The page fills the window, as before.
- **With tabs,** a `UITabBarController` takes the window, each tab holding a `UINavigationController` with one screen. **Tauri's own view controller, with the web view inside it, is moved whole to the screen of the tab in front.** The web view keeps its parent, which Tauri sizes it to. (The spike took the web view out alone.)
- **One web view for now.** The list and detail columns, each with its own, are the next part. A screen names the column it is (`Column`), of which there is one, so that part adds a column.
- **The web view is never inset by the system.** The page asks for the whole view (`viewport-fit=cover`) and keeps clear of the bars by `env(safe-area-inset-*)`, which on the Duo includes the side its bars stand down (0125).
- **iOS 26 is the minimum.** The Duo's bar behaviour and its regions are iOS 27.1's and a bar item's priority iOS 27's; each is behind `#available`.
- **On an iPad** the same controller gives the system's tab bar at the top. **On an iPhone the tab bar stays in place** on every screen (Aaron, 0125).

### The page's side

- **On iOS the shell draws no bar and no column header.** It shows one app. It tells the system its tabs (the bar's apps, in the bar's order, as places) and the bar of the app in front, and follows what the person chooses there.
- **The bar's items, for now, are three.** *Places* opens the app's navigation (its channels, mailboxes, lists or folders) where the app shows it as a panel, which on a phone is always. *Ask* opens the Ask box. *The person* opens their orgs, with adding and removing one, which the avatar opens on the Mac. All three panels are the page's, hung clear of the bar. *Replaced by [0127](0127-ios-navigation-stack.md) on 2026-11-25: the places are the first screen of each app's navigation stack, and the bar's items are Ask and the person.*
- **Counts** are what Home lists: conversations with something unread on Chat, and mail waiting on the person on Mail.
- **Each app and item is given its symbol in one place,** `apps/client/src/system/symbols.ts`.
- **The Mac is unchanged.** It asks `platform`, hears "mac", and draws its own bar.

### Ask

**Ask is an item of the navigation bar, at its end, on every tab.** It opens the page's Ask box, the quick switcher, as it does on the Mac.

- **It was to be the system's search tab** (`UISearchTab`), which stands apart from the other tabs, as Aaron wanted Ask to (0124). It was built that way first and seen in the simulator: **an iPhone's tab bar shows five tabs.** With the org's five apps and Ask it showed four and "More", with Docs and Issues under it on iOS 27.2, and Issues and Ask under it on iOS 26.5. Apple's guidance is to avoid "More" (0125), and its own apps with a search tab have four others.
- **So the five tabs are the org's five apps,** and Ask is in the bar above them, beside the person's item. Where the bars stand down the side, on the Duo, it is in that column with them.
- **The Search app, which Ask can open, is no tab.** It shows under the tab that was in front, with that tab's bar and its own title, until the person chooses a tab; choosing the tab already in front leaves it.
- **This is a change to what the mockups showed, and Aaron has not seen it.** The other ways are four apps and Ask as tabs, with the fifth app under "More"; or a sixth tab only where there is room, as on the iPad. Either is a change to what the page says and to nothing else.

## Not in this part

Each is a later part of step 5, in the plan's order.

- **Two web views and the split view.** One pane everywhere for now, including the Duo opened like a book and the iPad.
- **A list form and a detail form of each app.** The apps show as they do in a narrow column on the Mac. Their own toolbars are still the page's, under the system's bar.
- **The page's sheets and menus under the system's bars.** The page's panels (Ask, the person's orgs, an app's places, any sheet) are drawn by the page, so the system's bars stay lit beside them. 0125 has the cure: the system's own sheets, holding our content.
- **`overflow`, `task`, groups and priorities** are in the contract, checked by the gate and drawn by Swift, and no page sends them yet beyond the three items above. The list and detail forms will.
- **The keyboard, long presses, Dynamic Type, the pointer.**
- **Opening a link or a file outside the app,** still the Mac's alone (0121).

## What was seen

In the simulators of Xcode 27.2, on 2026-11-25, with `scripts/ios-test.sh`: the app as built, a real server, and a test that finds the system's bars as VoiceOver does. Nothing here was run on a device; no build was signed.

| Simulator | iOS | What the system drew | The test |
|---|---|---|---|
| iPhone 17 | 26.5, the minimum | The tab bar along the bottom, the navigation bar at the top | Passed |
| iPhone Duo, closed | 27.2 | Both down the trailing side: the bar's items, then the five tabs | Passed |
| iPad Air 11-inch | 27.2 | The tab bar floating at the top, with the bar's items beside it | Passed |

On each the test:

- finds no tab bar on the enrolment form, and after enrolling finds five tabs, by name, with Home in front and none under "More";
- chooses Mail's tab, sees Mail and the bar take Mail's title, and **measures that no text of the page lies under the system's bar**;
- opens Mail's places from the bar's item and closes them with it; opens Ask from its item; opens the person's orgs from theirs; and sees each close when a tab is chosen;
- goes to the background, has someone else post, and on return sees Home show the message and **Chat's tab count 1**;
- removes the org from the device, from the person's item, and sees the tab bar and the navigation bar go and the enrolment form come back.

**Not seen:**

- **The Duo opened,** in either position. The simulator's pose is set by buttons in Device Hub's window and by nothing else; the spike pressed them by scripting that window, and on this run Device Hub gave a script no window to press. The placing of the bars in those poses is the system's own and was seen in the spike (0125); the page's side is in the stories at those sizes. Aaron's Duo is the test.
- **A real device,** VoiceOver itself, right to left, and Dynamic Type.
- **The partly folded pose,** whose region the page is told of and does nothing with yet.

**Found on the way, and fixed:**

- **iOS zoomed the page in** when a field took the keyboard, and left it zoomed, with the app scrolled partly off the screen under the system's bars. The enrolment form's fields did it. The page now says it is not to be zoomed (`maximum-scale=1`), as an app's page should; text will grow by Dynamic Type instead.
- **The system does not read a tab's badge out everywhere.** On the iPad's bar at the top the count was drawn and not in what VoiceOver is given. The count is now the tab's value as well.
- **Removing an org asked about "this Mac"** on an iPhone. The question now names the device it is on.
- **A fresh clone could not build the iOS app:** the Xcode project is written from `project.yml`, which wants two folders that only a build makes. The test script makes them.

**The system's own tabs are found three ways by a test:** as a tab bar's buttons by name along the bottom, and as buttons with the page's ids at the top and down the side. The test looks for both.

## Consequences

- `gen/apple/Sources/coldline-app/main.mm` is ours now, not only Tauri's: it registers the shell. The project was already kept in the repository (0121).
- The simulator test (`scripts/ios-test.sh`) runs on a simulator of its own, which it makes: a simulator someone uses may hold their accounts.
- CI runs the Swift model's tests on the Mac. It still cannot build or run the iOS app (0121's open part).
- `Stack`, `StackBar`, `PaneStack`, the page's own phone bar and the `TabBar` stand-in are not used by the app. They stay for Storybook until the list and detail forms replace the mockups that use them.
- A new iOS bar symbol, tab or item is a change in three places that the tests hold together: the enum in `shell.rs`, `symbols.ts`, and an example in `ios/Contract` if the shape changes.
