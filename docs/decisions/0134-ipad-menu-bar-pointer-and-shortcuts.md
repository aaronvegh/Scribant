# 0134: The iPad's menu bar, keyboard shortcuts and pointer

- **Date:** 2026-11-28
- **Status:** Decided by Claude (technical, delegated). The plan asks for the iPad's pointer and the Mac's keyboard shortcuts; how is a technical choice.
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0047](0047-menu-bar-and-settings-window.md), [0074](0074-app-commands-in-the-menu-bar.md), [0126](0126-the-ios-shell-plugin.md), [0132](0132-the-touch-idiom.md), [0133](0133-ios-context-menus.md)

## Question

Step 5 of the plan asks for "the pointer, and the Mac's keyboard shortcuts" on the iPad. On the Mac the page describes the menu bar, and Rust builds it with its shortcuts (0047, 0074). On iOS that description was checked and then dropped, so no shortcut worked. Under a pointer the touch idiom had also turned hover off, and a secondary click opened WebKit's text menu (Copy, Look Up) instead of the menu the Mac's right-click opens.

## Decision

### The system's menu bar

iPadOS 26 has a menu bar, shown from the top of the screen, and holding ⌘ lists its shortcuts. Its commands are what a keyboard reaches on any iPhone or iPad. So the shortcuts are the system's own, from the system's menu bar, not keys the page listens for.

- **A new command, `main_menu`,** gives the shell the page's part of the menu bar. It is the main page's alone, and each one given replaces the last. The shell builds it with `UIMainMenuSystem`, which needs no app delegate. Tauri owns the app delegate.
- **What goes where:**
  - **App menu:** Coldline's Settings…, after the system's own Settings.
  - **File menu, at the top:** the focused app's commands (such as New Message), Add an Org…, and the orgs.
  - **Menus of its own, after View:** the focused app's menu (such as Mail's Message), and Apps, with Go To… (⌘K), each app (⌘1 to ⌘9) and Previous and Next App (⇧⌘[ and ⇧⌘]).
  - **The system's own:** Edit, View and Window stay as they are.
- **What the Mac has that the iPad leaves out:**
  - Focus and Split, since there are no columns to lay out.
  - Close, since a column is not closed.
  - Check for Updates, since updates come from the App Store.
  - The Mac's standard items (Hide, Quit, Minimize and the rest).
  - The system's New Window, since the app has one window and ⌘N is New Message.
  - Find, since nothing answers it.
- **The ids and shortcuts are the Mac's.** A chosen command comes back as the event `command`, and the page acts on it as it acts on the Mac's `menu` event. Previous and Next App go round the tabs.
- **The gate:**
  - Shortcuts are checked as the Mac's are, and each is given once.
  - Ids may hold `:` (`app:chat`).
  - Submenus are one level deep, and a submenu has no shortcut of its own.
  - There are at most 8 menus and 100 commands.
  - A menu of its own needs a name; one added to the system's has none.
- **How a command reaches the page:** it goes up the responder chain to the tab bar controller, which is in the chain whatever has the keyboard, and which tells the main page.
  - Moving the web view to another tab's screen takes the keyboard from it, so when a tab is chosen the web view in front takes it back. A shortcut then works at once after a tab changes.
  - While a sheet or popover is over the app, the controller answers no command, so the commands behind it are greyed and their keys do nothing.
  - A command does not repeat while its keys are held.
  - The page's shortcuts take priority over the system's while a field has the keyboard, as on the Mac.
  - A command that acts in the list, as Go To does from the list's Ask, says so (`inList`). Where the list lies over what is chosen, the shell brings the list out first (0135).

### The pointer

- **Hover is a pointer's, never a finger's.** A message now marks itself by React Aria's hover, as the list's rows already did, and no longer by CSS `:hover`, which a tap leaves behind. The touch idiom's rules that turned hover off are gone. A finger shows nothing; an iPad's trackpad or mouse marks a message and shows its toolbar, as on the Mac.
- **A secondary click opens the system's context menu (0133)** with the same items as a long press. The system asks for the menu at once on a secondary click, so under a pointer the page arms the menu as the pointer comes over something with a menu, and again as a pointer's press begins, not only as a finger's press begins. Where the system's menu applies, the page keeps its own `contextmenu` from opening as well.

## Consequences

- **The contract changes together:** `main_menu`, `ShellMainMenu`, `ShellMainMenuPart`, `ShellCommandItem`, `ShellMenuPlace` and the event `command` change in the gate, the Swift model, the examples and the bridge.
- **The simulator walk:**
  - With a keyboard attached, iPadOS shows no keys. The walk's keyboard check now passes both ways: with keys, the composer sits on them; without, the page keeps its height.
  - The walk presses ⌘3, ⇧⌘[ and ⌘K, and checks Mail, Chat and Go To in turn. (Since 2026-12-14 it no longer presses ⇧⌘[: the simulator missed the key in run after run, and Aaron dropped it as something the walk must show. The shortcut itself stays.)
  - It does not right-click a message. The simulator gives the page no pointer's hover, so only the click itself arms the menu, and that raced the system's request for the menu: the menu came in one walk of three. On a device the hover arms it first. Aaron chose to check a secondary click on his iPad instead (2026-11-28, "Check it on device (Recommended)").
- **Go To:** ⌘K opens Go To from the system's menu bar. A field of the page's could not take the keys that follow, so Go To on iOS is the system's own field and list ([0135](0135-go-to-in-the-system-search-field.md)).
- **Seen on a device:** the simulator gives the page no pointer's hover and sends no Escape or Return, so these were checked by Aaron on his iPad with a keyboard and trackpad on 2026-11-28, and work: the menu bar and its shortcuts, a message marked under the pointer, a secondary click's menu, and Go To's keys.
