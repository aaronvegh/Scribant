# 0060: Chat in the shell

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, the last part of piece 6.
- **Spec sections:** 8.1, 8.2, 9.2, 9.4, 9.6

## Question

With Chat's components (0058) and the person's verbs (0059) in place, the app had to put Chat in the shell and connect it to the core. That meant settling:

- where Chat's state lives, given that the shell asks each app for its title and navigation as well as its content;
- when a conversation is marked read;
- how links in messages open;
- how a notification opens what it is about.

## Decision

### Where Chat lives

- **Chat is the shell's first app,** pinned and open at start.
- **Its state lives in a hook, `useChatApp`,** called by a `Workspace` component that holds the shell for one account. The shell needs Chat's title and navigation as well as its screen, so the state sits above the shell. Keying the workspace by account starts each org afresh.
- **Chat remembers on this device,** per account:
  - the conversation last open;
  - the person's recent reactions.

  Both are conveniences, kept in local storage. A missing value is no loss.

### What it shows, and from where

- **Live queries (0043, 0054, 0057):**
  - the list of conversations;
  - the open conversation and the open thread;
  - the directory;
  - the conversation's own object, for its description, `@channel` rule and version;
  - its annotations, for who has joined.
- **The person's verbs on the conversation (0059)** are asked when it opens, and again when its version or the connection changes. They decide:
  - each message's actions;
  - what stands at the foot of the conversation: the composer; Join for a channel not joined; or a line saying the channel is archived, or that only named posters post there.
- **The details sheet** takes who was added to a private channel, and an announcement channel's posters, from the channel's grants. The server gives these when online, and they are asked again as the outbox changes.
- **Presence (spec 8.1):**
  - the open conversation is watched for who is typing;
  - direct conversations are watched for who is online, up to 24 of them, well within an account's 256 watches.
- **Link previews** are asked of the core (0055) for up to three links in each message.

### Reading

- **A conversation is marked read through its newest message** that the server holds, as the person looks at it: the window shown and focused.
  - The mark only moves forward, except through Mark unread, which moves it to the message before the one chosen.
  - The core replaces a mark not yet sent (0057).
- **The "New" line stays where it was when the conversation opened,** so marking it read does not take the line away while the person reads.

### Writing

- **Posting clears the draft.**
- **A reply's draft is kept on its thread.**
- **Editing happens in place,** in a composer holding the message, with Save and Cancel.
- **The person's typing is passed to the core at most every three seconds.** It is stopped on sending and on leaving.
- **A new channel or direct conversation gets its id from the device,** so it opens at once, still pending, as decision 0057 shows it.
- **A direct conversation is opened through Chat** only when the person's list has none with exactly those people.

### Links and notifications

- **A `coldline:` link opens in the app:**
  - a conversation opens;
  - a message opens its conversation;
  - a reply opens its thread.

  Other objects wait for the apps that show them.
- **A web or mail link opens outside the app** through `open_link`.
  - It accepts only `http`, `https` and `mailto` links, of at most the link previews' length, without control characters.
  - On the Mac it hands the link to `/usr/bin/open` as one argument, never through a shell.
  - The iPhone and iPad open links through UIKit, which their shell adds in its step.
- **Clicking a notification** switches to its account and opens what it is about in Chat.

## Why

- **State above the shell** is what the shell's contract asks for. One hook keeps Chat's rules in one place.
- **Reading by looking** matches what people expect, and leaves the count alone for messages that arrive while they are away.
- **`/usr/bin/open` rather than Tauri's opener plugin.** The plugin brings in `zbus`, the D-Bus library for Linux, whose crates the RustSec database lists as unmaintained. Accepting that would need advisory exceptions for code the app never builds. `open` needs no dependency and no `unsafe`. Checking the scheme in Rust keeps the web view from opening anything else.
- **Asking for grants only in the details sheet** keeps the server out of the way of reading. Who was added to a channel matters only to someone looking at its people.

## Consequences

- **Client:**
  - `chat/ChatApp.tsx` (`useChatApp`, the conversation, thread, message, details and new channel parts);
  - `chat/hooks.ts` (the verbs, presence and remembering);
  - `chat/logic.ts`, with its tests;
  - `chat/Previews.tsx`;
  - `App.tsx`'s `Workspace`;
  - `OsNotifications` passing what a notification is about;
  - Chat's strings in `app.ftl`.
- **UI kit:**
  - the composer reports typing;
  - the details sheet takes `edit` and `share` separately, and lists an announcement channel's posters, with a story.
- **App:** the `open_link` command and the bridge.
- **Next (piece 7):** the end-to-end test drives two clients through a conversation, a thread, a mention and an access change.
