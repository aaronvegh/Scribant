# 0058: Chat's UI components

- **Date:** 2026-11-16
- **Status:** Decided. Aaron chose how message actions and times are offered; Claude decided the rest, as Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, the second part of piece 6.
- **Spec sections:** 8.1, 8.2, 9.2, 9.4, 9.6

## Question

`focus-chat.png` shows Chat's navigation, a conversation and a thread. It does not show:

- how a person acts on one message;
- how they choose when a message is sent, or when they are reminded;
- how Chat looks in a narrow column or on an iPhone.

The components must also hold up to the checks every story gets (decision 0016): axe in every theme and size class, and screenshots.

## Decision

### Where the components live

- **In `@coldline/ui`, under `chat/`,** with no dependency on `@coldline/bridge`. The kit declares its own types (`ChatMessage`, `ChatConversation`, `ChatList` and the rest), shaped like the bridge's views, so the app passes those views straight in.
- **A `ChatEnvironment`** gives the components what only the app knows: who the user is, each person's name and colour, how to open a link, and the time. Stories give a fixed time, so screenshots never change.
- **Rich text is rendered as React elements,** never as HTML. Every node and mark of Coldline Rich Text has its element. A mention shows the person's current name, and stands out when it is about the user: them, a group of theirs, `@here` or `@channel`.

### Acting on a message (Aaron's choice)

- **A toolbar at the message's top corner,** shown on hover or keyboard focus. It holds three quick reactions (👍 👀 ✅), the emoji picker, reply in thread, and ••• for the rest: Edit, Pin, Save, Remind me, Mark unread, Copy link and Delete.
- **Right-click opens the same menu.** On a touch screen a long press opens it.
- **The toolbar is hidden by opacity, not removed,** so the keyboard can reach it and show it.
- **Deleting asks first.**
- **What a person may not do is not offered.** The component takes the person's abilities on the message (react, reply, edit, delete, pin). A message still on its way, or refused, offers no actions until the server has it.

### Choosing a time (Aaron's choice)

- **Send has a menu beside it:** tomorrow at 9:00, Monday at 9:00 (unless Monday is tomorrow), and Send later… with a date and time.
- **Remind me offers:** in 20 minutes, in an hour, tomorrow at 9:00, next week (Monday at 9:00), and Custom….
- **A custom time must be from now to a year ahead,** as Chat requires (0056). The field is React Aria's date picker, which reads and writes the time in the device's time zone and the person's locale.
- **A scheduled draft stays in the composer,** with a strip above it: "Sends tomorrow at 9:00 · Change · Cancel".
  - Editing it keeps its time.
  - Cancel keeps the text as a plain draft.
  - Send becomes Send now.
- **A message with a reminder shows a bell and its time.**

### The conversation

- **Messages are a WAI-ARIA feed of articles.**
  - A feed may hold only articles, so the day lines and the "New" line are plain text between them.
  - The spinner for older messages sits above the feed.
  - Each article is named by its author and time.
- **Messages from one person within five minutes, on one day, run together** under one name. A day line or the "New" line starts a new group.
- **The "New" line** goes before the first message, after the read mark, that someone else wrote.
- **Older messages load as the top comes into view.** The scroll stays put when they arrive, and stays at the end when new messages come in while the person is there.
- **Who is typing** shows on one line over the composer. The line keeps its height when nobody is typing, so the composer does not jump.
- **In a narrow column (under 900 px),** an open thread takes the conversation's place, with a way back, and the column's title names the conversation.

### Navigation

- **The sections of the list:**
  - Starred, each space, and Direct messages;
  - while searching: conversations, channels to join, and people to message.
- **Filters:** all, unread and mentions.
- **A row's name for assistive technology** is its visible name followed by hidden text such as ", 2 unread, 1 about you". The visible text is then part of the name, as WCAG asks.
- **A count is filled when it holds mentions.**

### Emoji

- **The picker's data is `emojibase-data` (MIT), English, compact.** It loads on first use, so it does not weigh on start-up.
- **One group shows at a time,** chosen from a row of icons over the grid. The person's recent emoji are the first group.
- **Search covers every group,** by name and tag, and shows at most 200.
- **Skin-tone modifiers are left out** as entries of their own.
- **Only emoji up to version 16 are offered,** the newest that macOS and iOS 26.0 draw (spec 9.3). A newer one would show as an empty box there. A reaction someone sends with one still shows as it comes.

### Sheets

- **New channel:** its space, name, kind and topic. The kind can't be changed once the channel is made.
- **New message:** choose up to 49 other people.
- **Details:** a channel's name, topic, description and the `@channel` rule; its members, for a private channel; and Leave and Archive. A direct conversation shows its people only.

## Why

- **A kit without the bridge** keeps the components testable in Storybook with plain data, as every other component is.
- **Hiding by opacity** is the only way a hover toolbar stays reachable from the keyboard.
- **Separators in a feed fail axe,** and break the pattern screen readers use to move from message to message. Plain text keeps the days and the "New" line readable.
- **A real date picker** gives locale-aware parts, keyboard stepping and a calendar for free, and React Aria is already the kit's base.
- **One group at a time** keeps the grid to a few hundred options. All of them at once, about 1,900, was slow to open, and crashed the test browser.
- **`emojibase-data`** is current with Unicode, carries names and tags for search, and has a licence `deny.toml` and `npm-licences.mjs` accept.

## Consequences

- **UI kit:**
  - in `chat/`: `MessageRow`, `MessageActions`, `MessageList`, `RichText`, `EmojiPicker`, `ConversationNav`, `ConversationHeader`, `ChatComposer`, `ThreadPane`, `ChatLayout`, `ConversationPane`, `TypingLine`, `PostingBar`, `NewChannelSheet`, `NewMessageSheet`, `ChannelDetailsSheet`, `LinkPreviewCard` and `WhenDialog`, with their types and environment;
  - `DateTimeField`, a component of its own;
  - `Composer` gains a menu beside Send, and a label for it.
- **Dependencies:** `@internationalized/date` and `emojibase-data`.
- **Strings:** Chat's, the emoji picker's and the date field's, in `ui.ftl`.
- **Stories** cover every component, with interactions, in every theme and size class.
- **Next (piece 6c):**
  - the client learns the person's verbs on a conversation, so that it can offer only what they may do;
  - the app puts Chat in the shell with these components.
