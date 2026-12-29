# 0074: The focused app's commands in the menu bar

- **Date:** 2026-11-18
- **Status:** Decided. Aaron asked for the shortcuts; Claude chose how they reach the menu bar.
- **Spec sections:** 9.2, 8.2, 8.3

## Question

Aaron, using Mail with the fixture org (decision 0071), asked for:

- "New" in place of "Write" for new mail;
- keyboard commands that target the app in front: ⌘N for new mail when Mail is active, ⌘Return to send, ⇧⌘F to forward, and the rest.

The menu bar (decision 0047) has only the shell's own items: orgs, the layout, the apps. Nothing lets an app add its own.

## Decision

- **The focused app adds commands to the menu bar.** Each has an id, a label from Fluent, a shortcut, and whether it is enabled. They go in two places:
  - at the top of the File menu, such as New Message;
  - in a menu of the app's own, after View, such as Mail's Message menu.
- **Only the focused app's commands are shown,** so a shortcut acts on the app in front. Switching app changes them.
- **Mail's shortcuts are Apple Mail's:**
  - File ▸ New Message ⌘N.
  - Message ▸ Reply ⌘R, Reply All ⇧⌘R, Forward ⇧⌘F, Archive ⌃⌘A, Mark as Unread ⇧⌘U, and Star or Unstar ⇧⌘L.
  - The Message items are enabled while a conversation is open. Archive is enabled only where the conversation is read in a mailbox.
- **Chat's:** File ▸ New Message… ⌘N and New Channel… ⇧⌘N.
- **⌘Return sends from anywhere in the compose sheet,** not only from the body. It is a key in the sheet, not a menu item, because a menu's shortcut is taken before the field with the focus sees it.
  - Changed by [0075](0075-mail-compose-windows.md): the sheet is now a compose window, and ⌘Return sends from anywhere in it.
- **Mail's button for new mail says "New".**

## Why

- **Mac people know Apple Mail's keys.** Using its keys, rather than ones of our own, makes them work from the first day.
- **A command belongs to the app in front.** If every app's commands were in the bar at once, ⌘N would be ambiguous and the menus would be long.
- **Commands are described like the rest of the bar.** The Rust shell checks them as it checks the shell's items, so a bad shortcut is refused, not silently dropped.
- **The latest command is run.** The menu bar is described again only when what it shows changes. A chosen item looks up the app's current command by id, so it acts on what the app shows at that moment.

## Consequences

- `useChatApp` and `useMailApp` return their commands beside their view. `Workspace` passes the focused app's commands to `App`, which builds the bar.
- New apps add commands the same way.
- Mail's composer moving to a window of its own (Aaron's review) will bring a Send item for that window.
