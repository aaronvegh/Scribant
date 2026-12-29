# 0078: Search, notification settings and Home in the client

- **Date:** 2026-11-18
- **Status:** Decided. Aaron chose where search lives, what fills "Needs you" and how Home shows several orgs; the rest are Claude's choices, as Aaron delegated the technical ones. Phase 1 step 17.
- **Spec sections:** 8.6, 9.4, 9.6

## Question

Steps 8 and 9 built notifications and search in the server and the client core (decisions 0033 and 0035). Step 17 puts them in the Mac app, with Home. The spec does not say:

- where full search lives, beside the quick switcher;
- what puts an item in Home's "Needs you" row before the assistant (8.9) exists;
- how Home shows several orgs at first;
- where notification settings are changed;
- what Home shows of apps that do not exist yet.

## Decision

### The quick switcher and the Search column

- **⌘K, or the Ask box, opens the quick switcher.** It is a popover under the Ask box, which now appears in the bar (decision 0044 kept it out until there was something to open).
  - As the person types, it lists the matches of the core's switcher (decision 0035): conversations, people and saved searches on the device, and titles from the server when online.
  - Arrow keys move, Return opens, Escape clears the words, then closes. With nothing typed, it shows recent searches.
  - Focus stays in the field. Until the arrows mark a row, the first row is the default, marked as one, and Return opens it: the top match, as Spotlight opens its top hit. While matches are still on their way from the core, the default is the last row, so Return never opens a match the person has not seen.
  - The menu bar's Apps menu has **Go To… (⌘K)**, which opens it, as a Mac app lists its shortcuts.
  - A person opens the direct conversation with them; a conversation, mail or a space opens as a search result does; a saved or recent search runs in the Search column.
  - Its last row is always **Search everything for "…"**.
- **Full search is an app column, Search,** like Chat and Mail, so it works in Split beside them and stays open while results are opened.
  - The sidebar holds the filters of decision 0035: type, within a channel or space, author, dates, has attachments, state and the trash. It also holds the saved searches, and the recent ones.
  - Results are by relevance or newest first, 50 to a page, with their snippets.
  - Opening a result brings forward the app that shows it, at the item: a message in its conversation, scrolled to and marked for a moment, and a reply in its thread; mail in its conversation; a mailbox at its Inbox.
  - Two kinds of result have no app to show them yet, so Search acts on them itself. A space narrows the search to what is in it, newest first. A file opens in the Mac's app for it, as Spotlight opens one.
  - **A result older than what the device holds is read back to before it opens.** Sync holds only a conversation's newest messages, and Mail's newest items (decision 0054). The core's `reveal` reads the conversation, or Mail, back page by page until it holds the result, with everything newer, so there is no gap and reading back carries on from there. A reply is read back with the message it answers. This needs the device online; offline, the person is told so.
  - A search runs a moment after typing stops, and again when the device comes back online, since only the server searches. It is kept among recent searches when the person presses Return or opens a result, not at every pause in typing.
  - A search can be saved from the column, and named.

### Home

- **Home is an app tab,** first in the bar, as in `focus-home.png`. It greets the person by name, for the time of day.
- **"Needs you" holds up to three cards, by clear rules, in this order:**
  1. approvals asked of the person that they have not answered;
  2. mail waiting on them, soonest due first;
  3. direct messages and mentions not yet read.

  Each card says why it is there and opens the item. The assistant may write better cards later.
- **Then the lists:**
  - unread conversations and mentions;
  - Waiting on me;
  - Waiting on others;
  - pinned items.

  Each lists what the person can see, newest or soonest first, and opens the item.
- **Pinned items are what the person starred:** channels and direct conversations in Chat, and mail. There is no separate pin.
- **Home shows the current org at first,** with a switch to show every org on this Mac together. Shown together, each item carries its org's colour and name (decision 0044). Changing org in the switcher changes Home's org.
- **What has no app yet is left out, not shown empty:**
  - today's meetings (Calls);
  - assigned to-dos and cards (Projects);
  - recently opened documents (Docs).

  Each comes with its app.
- **One live query, `home`, per account,** in the client core, built from what the device already holds: Chat's conversations, Mail's lists and the notifications. It changes as they do, offline too.
  - **Whose mail is it?** What waits on the person, or asks their decision, is in their own mailbox, or in a role mailbox where they claimed it and have not marked it done. Unclaimed mail in a role mailbox is the team's, and Mail shows it. Mail in a mailbox they are a delegate for is its owner's. What they starred counts in any of their mailboxes.
  - **Waiting on me** holds approvals as well as replies (spec 8.6: "responses and approvals due"), soonest due first, then those with no date, newest first. **Waiting on others** holds mail the person's mailbox sent that nobody has answered.
  - **Unread** holds the conversations the person is in, not archived, with unread messages or mentions, newest first. Only mentions and unread direct messages make a "Needs you" card. A busy channel does not.
  - **The lists are whole.** A card in "Needs you" also stays in its list, so each list always says the same thing.
  - The rules use Mail's own: when a conversation waits (decision 0069), and when an approval is still asked.
- **How the page shows it** (Claude's choices, in piece 5):
  - The window opens on Home, as `focus-home.png` shows it.
  - The greeting uses the first of the person's names: "Good afternoon, Sam."
  - Each card has its app's glyph, the item's subject or conversation name, why it is there ("Priya Nair asks you to approve this by Wed, Nov 18"), and a button that opens it in its app.
  - The lists sit two abreast where there is room, one under another in a narrow column. A list with nothing in it is left out. With nothing anywhere, Home says that nothing needs the person.
  - The "Every org" switch shows only with more than one org on the Mac, and the Mac remembers it. Together, the orgs' lists are put in the same order each org's follow, and "Needs you" still holds three at most. Opening another org's item shows that org, then the item.

### Notification settings

- **The Settings window gains a Notifications section,** per org account. It has:
  - the org's default level for the person (everything, mentions, nothing);
  - quiet hours, with their time zone;
  - "Mute notifications on this Mac".
- **Each channel's details** gain its level, which can also follow the default.
- **A mail mailbox's level** follows the default until Mail's settings gain one.
- **Each change is made at once,** as a Mac settings window makes it. There is no Save button.
- **With several orgs on the Mac,** the section chooses one at the top, starting with the org the main window last showed.
- **A channel that follows says what it follows:** "As set above: Mentions and direct messages". The level is the nearest one set above the channel, as the server decides it, or `mentions` with none.
- **Turning quiet hours on** starts them at 22:00 to 07:00, in the Mac's time zone. The person then changes them. Turning them off clears both ends, since the server refuses one alone.
- **The client core gains two live queries:** `notificationSettings`, and `notificationLevel` on a container, which gives the level set on it and the one it would follow. Both change when another of the person's devices changes them. Muting stays each device's own.

## Why

- **Reading back to an old result** rather than showing it alone: a message out of its conversation cannot be replied to, reacted to or read in context, and a gap in what the device holds would break reading back, which works from the oldest message held.
- **Search:** a column is a place to work, where a sheet is a place to pass through. A person searching often opens several results in turn, which a column allows and a sheet does not. In Split, results sit beside the conversation they lead to. Aaron chose it.
- **"Needs you":** rules a person can predict are better than nothing, and better than a guess. They order things by what blocks others first. Aaron chose them.
- **The current org first:** Aaron chose it. The switch keeps both, as the spec asks.
- **Leaving out what has no app:** a section that is always empty is a stub, which the rules forbid.
- **Pins as stars:** both apps already let people star things. A second way to mark the same intent would be one too many.

## Consequences

- Step 17 is built in pieces, each its own pull request from `main`:
  1. the Search column, which the + menu also opens, with the routing that opens a result in its app;
  2. the quick switcher, whose last row and saved searches lead to the Search column;
  3. notification settings;
  4. Home's live query, with its end-to-end tests;
  5. Home's UI.
- Step 17 is done when end-to-end tests in `coldline-client-core`'s `tests/home.rs` cover each of Home's lists as its data changes, and search results respect access. `tests/search.rs` covers access since step 9; the Search column adds nothing the core does not check.
- `tests/home.rs` covers each list as Chat, Mail and a role mailbox change it, with "Needs you" in order and capped at three. Unit tests in `home.rs` cover the ordering rules.
- `tests/notification_settings.rs` covers the two live queries, with changes made on another of the person's devices.
- Spec 8.6 records these choices.
