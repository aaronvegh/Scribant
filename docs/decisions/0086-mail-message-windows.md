# 0086: A double-click opens mail in a window of its own

- **Date:** 2026-11-19
- **Status:** Decided. Aaron asked for a double-click on a message to open it in a new window, as in a Mac mail app. Claude chose how to build it, which Aaron delegates.
- **Spec sections:** 8.3, 9.2

## Question

A click on a conversation in Mail's list shows it in the reading pane. Aaron asked for a double-click to open it in a new window, for any message in a mailbox, as Apple Mail does. Drafts already open in a compose window (decision 0075).

This raised three questions:

- What does the window show, and what can be done there?
- The menu bar belongs to the main window (decision 0047). How do its Mail commands act on a message window?
- How does the window do what only the main window can do: start a Chat conversation, and open a link to something else?

## Decision

- **A double-click or Return on a row opens its conversation in a message window.** A single click still shows it in the reading pane.
  - There is one window per conversation. Opening one that is already open brings it forward.
  - The window is titled with the subject.
  - It opens as read in the mailbox the list belongs to, so filing, claims and replies work as they do in the reading pane.
- **The window shows the conversation as the reading pane does,** with the same reader and the same actions.
  - Its toolbar is the window's title bar, with room for the window controls, as a compose window's is.
  - Opening it marks it read.
  - The reply at its foot is kept as a draft.
  - Reply, Reply All and Forward open a compose window.
  - Archive, Delete and Mark as Unread close the window, as they close the conversation in the reading pane.
- **The menu bar's Mail commands act on the window in front.**
  - Each menu event now carries the label of the window in front.
  - A message window acts on Mail's commands when it is in front: Reply, Reply All, Forward, Archive, Mark as Unread, Star and New Message. The main window ignores them then.
  - The shell tells the main window whenever a window comes to the front. Each message window tells it what the menu shows of its conversation: whether it is starred, and whether it can be archived. So the Message menu is shown and enabled for the window in front, whichever app the main window has focused.
- **Discuss in Chat and links go to the main window,** which comes forward.
  - Chat starts the conversation there, in the message's org, switching to that org if needed.
  - A link opens in the app that shows what it names, as it does from the reading pane.

## Why

- **The same reader in both places.** The conversation, its reader and its reply were moved out of Mail's screen into `Conversation.tsx`, with the code for writing replies and forwards in `writing.ts`. The reading pane and the window use them alike, so neither falls behind the other.
- **The menu bar stays the main window's.** Letting each window set the menu bar would mean several pages agreeing on one menu. Instead the main window builds it, and only the commands go to the window in front.
- **The shell checks what a window hands on.** Only a message window may hand anything to the main window. Every id it names must be well formed, and it may name at most 200 people.

## Consequences

- **Rust shell:**
  - `message.rs` opens the windows (`open_mail_window`) and checks and passes on what they ask of the main window (`tell_main_window`, raising `mailWindow`).
  - It tells the main window which window comes to the front (`windowFocused`).
  - The `menu` event carries the window in front.
  - A `message-window` capability lets the title bar move and zoom the window, and the default capability covers `message-*`.
- **App:**
  - `message.html`, `MessageApp.tsx`, `message.ts` (its address, label and commands, with unit tests) and `windows.ts` (the main window's view of message windows).
  - The list's `onOpen` and the reader's `titleBar` are new in `@coldline/ui`.
- **Stories:**
  - `Mail/List › OpeningInAWindow` covers a double-click and Return.
  - `Mail/Reader › InAWindow` covers the title bar.
- Spec 8.3 records it.
