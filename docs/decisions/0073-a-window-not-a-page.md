# 0073: The Mac app is a window, not a web page

- **Date:** 2026-11-18
- **Status:** Decided. Aaron asked for it after using the app; Claude chose how.
- **Spec sections:** 9.2

## Question

Aaron used the Mac app with the fixture org (decision 0071) and found it "too clearly a web view inside an empty window":

- The whole page scrolled and bounced, title bar and all, when he scrolled over the title bar.
- A right-click anywhere showed the web view's own menu, with Reload.

He wants the app to feel as native as possible. Spec 9.2 says the Mac app has a native menu bar (decision 0047), but nothing about how the window behaves under the pointer.

## Decision

- **The page never scrolls.** The window's content is fixed, title bar included, and does not bounce. Only the panes inside it scroll: lists, conversations, mail.
- **Right-click shows a native menu, or none.**
  - In text the person can edit: Cut, Copy, Paste and Select All.
  - Over selected text that cannot be edited: Copy.
  - Anywhere else: nothing, as in a Mac app's chrome.
  - A component with its own menu, such as a chat message, still shows that menu.
- **The menu is built natively from the UI's description.** The UI sends standard items and separators, labelled from Fluent, and the Rust shell checks them and shows the menu at the pointer. It refuses any other kind of item, so a right-click cannot raise a menu-bar action.
- **Selection is as in a Mac app.** The interface's own words (labels, buttons, the nav) cannot be selected, and the pointer stays an arrow over them. What people write can be selected and copied: message and mail bodies, fields and the composer.
- **Images and links are not dragged out** of the window as a web page's are.

## Why

- **A window that scrolls as a whole is a page.** No Mac app moves its title bar.
- **Reload has no place in an app.** It would also throw away what the UI holds, such as an unsent reply.
- **macOS should do the editing.** Its own Cut, Copy and Paste items work with the system's services and the person's shortcuts. Labels in Coldline's words keep the menu in the person's language (decision 0045).
- **Limiting the menu limits its reach.** Allowing only what macOS acts on keeps the new command from becoming a second path into the app's actions.

## Consequences

- `context_menu` is a new command, and `useContextMenu` installs the menu in each window.
- Selection and scrolling rules live in the app's stylesheet. Storybook, which is not the app, keeps browser behaviour.
- Further work toward the same aim follows from Aaron's review: Mail's composer in a window of its own, a prompt before closing it, and attachments by drag and drop.
