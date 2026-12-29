# 0057: Chat's list of conversations, and read marks

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, the first part of piece 6.
- **Spec sections:** 8.1, 8.2, 9.2, 9.6

## Question

Chat's navigation (`focus-chat.png`, and the narrow navigator in `split-chat-docs-bugs-narrow-navigation.png`) lists:

- the starred conversations;
- the channels the person joined, by space;
- their direct conversations.

Each shows how many messages are unread, and the list can be filtered to the unread ones or to mentions. Decision 0052 declared the kinds for this: `coldline.chat.starred`, `coldline.chat.read` (with `through` and `at`) and `coldline.chat.saved`. Because those kinds belong to Chat, only Chat can write them, and Chat had no actions for them. The client had no list either. This decision settles:

- the actions that set the kinds;
- what "unread" and "mentions" count;
- where the counting happens.

## Decision

### Chat

- **`conversation.star` and `conversation.unstar {conversation}`** set or clear the person's starred annotation on a channel or direct conversation.
- **`conversation.read {conversation, through}`** sets the person's read mark to one of the conversation's own messages, with the time it was set. Any such message may be given: an earlier one marks the rest unread, as spec 8.1's "mark unread" asks. A reply, or a message from elsewhere, is refused.
- **`message.save` and `message.unsave {message}`** save a message (or a reply) for the person, or unsave it.
- Each annotation is private, so it is synced only to the person's own devices.

### What is unread

- **Unread messages:** messages in the conversation that came after the read mark.
  - Messages the person posted themselves are never unread.
  - System notices are never unread.
  - Replies in threads are not counted; replies to the person reach them as notifications.
- **Where counting starts without a read mark:**
  - in a channel, from when the person joined it, so joining a busy channel doesn't show 200 unread;
  - in a direct conversation, from its start, since everything in it is addressed to them.
- **Mentions:** the person's unread notifications on messages in the conversation (and on replies under them) that came after the read mark. These are mentions, direct messages and replies, as the store decided (0033, 0053). Reading the conversation clears its mentions from the list without changing the notifications themselves. (Changed 2026-11-19: replies are read by opening their thread, which marks their notifications read, [0088](0088-thread-replies-read-in-their-thread.md).)
- **"After" compares message ids.** Ids are `UUIDv7`, and the conversation view orders messages by id too.

### The client

- **A live query, `conversations`,** gives the list:
  - `starred`: channels by name, then direct conversations;
  - `spaces`: the joined channels, grouped by space, each group sorted by name;
  - `direct`: direct conversations, the newest message first;
  - `others`: channels the person could join, not archived.
- **Each entry carries:**
  - its kind, name, topic and space;
  - the other people in a direct conversation;
  - whether it is joined, starred or archived;
  - `unread` and `mentions`;
  - the message it is read through;
  - when its newest message was posted;
  - whether a change to it is still pending.
- **Changes not yet final show at once:** a star, a read mark, a join or leave, a channel being made and a direct conversation being opened.
- **Counting runs in SQLite** over the local objects (a new index on type finds channels, direct conversations and spaces). The list reruns on every change to objects or the outbox, so it doesn't read every message into memory.
- **A newer read mark replaces an older one** the outbox has not sent, unless something else waits on it, as draft saves do (0056).
- **Calls:** `star`, `mark_read` and `save_message`, with Tauri commands and the bridge. A message view gains `saved`.

## Why

- **The read mark is a message, not a time.**
  - A time on a device can disagree with the server's.
  - A message is exactly what the person saw.
  - Marking unread is just marking an earlier message.
- **Counting from joining** matches what people expect of a channel they have just joined.
- **Counting on the device** works offline and shows at once. The client already holds each conversation's newest messages and the person's notifications, so the server is not involved.
- **Mentions taken from notifications** keep one rule for what is about someone: the store's, which already handles groups, `@channel` and replies in followed threads.

## Consequences

- **Chat:** a `marks` module with the five actions; its documentation table.
- **Model:** `builtin::chat_starred`, `chat_read`, `chat_saved` and `chat_membership`.
- **Client:**
  - `conversations::{ConversationList, SpaceSection, ConversationEntry}`;
  - `LocalStore::conversation_list` and `objects_of_type`, with the local schema's migration 7;
  - `LiveQuery::Conversations`;
  - `Account::star`, `mark_read` and `save_message`, and `MessageView.saved`;
  - the commands and the bridge.
- **Tests:**
  - over a real server: Chat stars, marks read (forwards and back) and saves, and refuses what does not fit;
  - in the client: the list's counts, sections and pending changes, and the replacing of read marks;
  - against a real server: Bob's unread messages and mention, read and starred on one device and followed on the other.
- **Next:** the Chat UI builds on this list (the rest of piece 6).
