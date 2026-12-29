# 0070: Mail's tools in `coldline mcp`

- **Date:** 2026-11-17
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 16, piece 6.
- **Spec sections:** 8.3, 8.7

## Question

Decision 0063 gave `coldline mcp` Chat's tools in step 14 and left Mail's tools for step 16, when Mail is built. This piece adds them, so Claude reads and answers mail as it does Chat. It must settle:

- which tools there are, and what they leave to the app;
- how mail names people, groups and mailboxes in a tool's words;
- which mailbox a reply or a filing is made in;
- how the tools show mail to a model.

## Decision

### The tools

They are on the same server as Chat's, and work as Chat's do (decision 0063). They read from the device's synced store, write through the outbox, and a change waits for the server's answer, so a refusal is the tool's error.

| Tool | What it does |
| --- | --- |
| `mailboxes` | The user's mailboxes, with unread counts and delegates; their folders and labels; how many drafts. Opening Mail makes the user's mailbox, as in the app. |
| `list_mail` | A mailbox's list (`inbox`, `sent`, `archive`, `starred`, `drafts`, a folder or a label), newest first. Each conversation shows what the app's row does. Filters: unread only, and needs reply (waiting on others, in Sent). It reads older mail from the server until it has enough. |
| `read_mail` | A conversation, oldest first: each item's sender, recipients, time and what it asks, then its words as Markdown. |
| `search_mail` | Mail the user can read, by words in its subject or text. |
| `send_mail` | New mail, from the user's own mailbox or a shared one they are in. It takes importance, respond-by, asking for approval, and sending later. The sending mailbox's signature follows the words, as in the app. |
| `reply_mail` | A reply to the sender, or to all, in the conversation. |
| `forward_mail` | A forward, with the person's words above the original. |
| `mark_mail_read`, `file_mail`, `star_mail`, `label_mail` | As the app's reading pane does them. |
| `decide_mail` | Approves or declines, once. |
| `claim_mail` | In a shared mailbox: claim, release, done, reopen. |
| `discard_draft` | Drops a draft, and cancels a scheduled send. |

`notifications` shows new mail with its subject and points to `read_mail`. `people` lists the shared mailboxes.

**Not tools:** Mail's settings (signatures, templates, rules, out of office, forwarding, folders and labels, delegates). They are the person's own choices about their mail, made once in the app's settings sheet, not part of reading and answering mail.

### Names

Mail addresses principals, and a person's mail goes to their mailbox's audience (decision 0065). A tool shows and takes names as the app shows them:

- a person or a group by the directory's name;
- a role mailbox as its address with an `@`, such as `support@`;
- any of them by id.

A name that matches more than one is an error, not a guess.

### Which mailbox

- **Replies and forwards** are sent from the mailbox the conversation reached the user through. That is their own if it is addressed to or from them; otherwise the first of their other mailboxes that it is in. This is what the app does when the person reads it there.
- **Filing** defaults to the same mailbox.
- **A claim** defaults to the one shared mailbox the conversation is in. If there are several, the tool asks for one.

### Reading does not mark read

`read_mail` does not mark mail read, as `read_conversation` does not in Chat. Marking mail read tells its sender (spec 8.3), so the model does it on purpose with `mark_mail_read`.

### The same logic as the app

Who a reply goes to, and "Re:" or "Fwd:" added once, follow decision 0069. They are unit tests in the CLI.

## Why

- **The tools a person uses to read and answer mail** are what Claude needs as a member. Settings tools would let a model change a person's rules and forwarding, which the person should choose in the app.
- **Names, not ids,** are what a model reads and writes well, and what the app shows.
- **No marking read on reading:** a read receipt is a message to the sender, and a model reading to answer a question has not "opened" the mail for its sender.

## Consequences

- `crates/coldline-cli/src/mcp/mail.rs` holds Mail's tools, on a second router merged with Chat's.
- `notifications` and `people` know about mail. The server's instructions name the Mail tools.
- **Spec:** 8.7 says Mail's tools are built.
- **Tests:**
  - Unit tests: who a reply goes to; the subject prefix; signatures; importance.
  - Against a real server and PostgreSQL, through the real binary over stdio: Ada asks Claude to approve something by a time. Claude finds it in its notifications and in its Inbox's Needs reply, reads it, approves it (a second answer is refused), replies, marks it read and archives it. Ada sees the decision, the receipt and the reply, finds it in Sent and by search, and an unknown recipient is refused.
