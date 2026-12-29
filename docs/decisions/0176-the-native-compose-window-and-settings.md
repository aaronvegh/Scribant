# 0176: In the native Mac app, the compose window's actions have a bar of their own, and settings are one window

- **Date:** 2026-12-13
- **Status:** Decided by Aaron, on the mocks in `spikes/6-native-mac`.
- **Spec sections:** 8.3
- **Changes:** [0075](0075-mail-compose-windows.md) (the compose window's toolbar), [0069](0069-the-mail-ui.md) (Mail's settings as a sheet in Mail)

## Question

The native Mac app (0174) builds Mail from mocks Aaron approves. Two of them differ from what was decided for the app before it:

- Decision 0075 put the compose window's actions in its title bar. In the first mock that bar was crowded, with no room left for the title.
- Mail's settings were a sheet in Mail, because the web app had no settings window of its own.

## Decision

- **The compose window's title bar holds the title alone.** Send, with its menu for sending later, Attach, Templates and Options sit in a bar above who the mail is to.
- **The app has one Settings window** (⌘,), with a tab for each app that has something to set. Mail's settings are its Mail tab, and Mail's sidebar opens it there.
- Aaron also approved: the people mail is to as chips, with an address outside the org in its own colour; the subject in the serif; the words typed as Markdown, with no formatting bar; a ticket's internal notes in orange; a support mailbox's Inbox shown by its tickets' states, chosen in a menu above the list; and the Quarantine under the Trash, shown only while something is held.

## Why

A Mac app has a Settings window, and people look for it under the app's menu. A title bar that shows the title says which of several open messages a window is.

## Consequences

- A new line typed in the app is a line break: `scribant-formats` reads and writes typed text that way for the bridge.
- The Settings window has a General tab, for the text size and the sidebar's colour, and gains a tab as each app has settings.
