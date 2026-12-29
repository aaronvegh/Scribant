# 0063: Claude's client: `coldline mcp`, Chat now and Mail with Mail

- **Date:** 2026-11-16
- **Status:** Decided. Aaron chose to deliver Chat's tools in step 14 and add the mail tools in step 16, when Mail is built. Claude made the technical choices.
- **Spec sections:** 8.1, 8.7

## Question

Step 14 of the Phase 1 plan is Claude's client: the `coldline` CLI enrolled as a device, with an MCP server on top of it (decision 0025). Its done-test was "Claude reads a channel, replies in a thread and answers mail through it in a test against a real server".

Two things had to be settled:

1. **The order.** Mail is step 16. In step 14 there is no mail to answer, so the done-test could not pass as written.
2. **The design.** How the server runs, which MCP library it uses, what tools it offers, and how a model writes rich text.

## Decision

### The order

Aaron chose: **Chat now, mail tools in step 16.** Step 14 delivers the MCP server with Chat's tools. Its done-test is "Claude reads a channel and replies in a thread through it". Step 16 adds the mail tools to the same server, and its done-test gains "Claude answers mail through the MCP server". The plan says so in both steps.

### The server

- **`coldline mcp`** serves the Model Context Protocol on standard input and output, on the CLI's own enrolled device (decision 0042). Claude Code starts it as a local MCP server. `--data-dir` and `--account` choose the device and the org, as for every device command.
- **It is a client like the Mac app.** It reads from the device's synced store and writes through the outbox. The server checks every change against the member's grants. It has no access of its own, and no admin role (decision 0025).
- **A tool that changes something waits for the server's answer**, up to 30 seconds. A refusal is the tool's error, in words, and the refused change is discarded so it is not sent again. A read after a change sees it.
- **A read waits until the device is live**, so it never answers from a store that is still catching up. A read of a conversation reads older pages from the server until it has enough messages to show.
- **Standard output carries only the protocol.** Logs go through `tracing`, as everywhere.

### The library

**`rmcp` 3.10**, the official Rust SDK of the Model Context Protocol, under Apache-2.0. Only the features in use are on: `server`, `macros` and `transport-io` in the CLI; `client` and `transport-child-process` in its tests. It brings no new licence, and `cargo deny` passes.

### The tools

| Tool | What it does |
| --- | --- |
| `list_conversations` | Who you are, the channels you joined by space, your direct conversations, with unread counts and mentions; the channels you could join |
| `read_conversation` | A conversation's messages, oldest first, with ids, authors, times, reactions and thread counts; `before` pages back |
| `read_thread` | A message and its replies |
| `post_message` | Posts in a conversation |
| `reply` | Replies in a message's thread, optionally also in the conversation |
| `direct_message` | Opens the direct conversation with people, by name, and posts there |
| `edit_message`, `delete_message` | Changes or deletes your own message |
| `react` | Adds or takes away a reaction |
| `mark_read` | Marks a conversation read, through its newest message or one given |
| `notifications`, `mark_notifications_read` | Your mentions, replies and direct messages, with the message each is about and where it is |
| `join_channel` | Joins an open channel |
| `people` | The org's people and groups, by name |
| `search` | Finds messages by their words, everywhere or in one conversation |

A conversation is named by its id or, for a channel, `#name`. A name shared by channels in two spaces is refused with both ids, so the model chooses.

Tools return text, in Markdown, because that is what a model reads best. Ids appear wherever another tool takes one.

### Markdown and rich text

Messages are rich text (decision 0027), which a model does not write. A new module in the client core, `markdown`, converts both ways:

- **Markdown to rich text:** CommonMark with tables and strikethrough, read with `pulldown-cmark` 0.13 (MIT). Each Markdown element becomes the matching rich-text node. Headings deeper than 3 become 3. What the format cannot hold stays as text: HTML as written, an image as its description, a link to a scheme the format refuses as its words. The result is checked against the format before it is sent, as the server checks it again.
- **Mentions:** `@Name` mentions a person or group by the name the directory shows, ignoring case. The longest name that matches wins, so `@Jonas Weber` is not `@Jonas`. A name must end at a word's end, and an `@` inside a word, as in an email address, is not a mention. `@channel` and `@here` work as in the app. Nothing is mentioned inside code.
- **Rich text to Markdown:** each node as Markdown, a mention as `@` and the person's name now, and a Coldline image as a `coldline:` link. Text is written as it is, without escaping, as a person reading it sees it.

A property test checks that any text gives a valid document or an error, and that a document's Markdown reads back as a valid document.

### What the client core gains

`Account::read`, a live query's result once, without watching it. The MCP server asks rather than shows, so it has no use for a watch.

## Why

- **Chat now, mail later** keeps phase order (CLAUDE.md, rule 2). Building mail tools before Mail would mean stubbing them, and rule 1 forbids that.
- **A local stdio server** is what Claude Code runs, and it needs no network listener, no token and no new way in. The device key stays in the CLI's files, as for every CLI command (decision 0042).
- **Waiting for the answer** gives the model the truth. A tool that said "posted" while the change sat in the outbox would leave the model unable to tell a refusal from a success.
- **Markdown** is the model's own way of writing, and it maps closely onto the rich-text format. A JSON document in the tool's input would invite invalid documents and waste the model's attention.

## Consequences

- Claude can take part in Chat in step 15, once the instance is up and Claude's CLI is enrolled. Claude Code then runs the server with `claude mcp add coldline -- coldline mcp`.
- Step 16 adds the mail tools to `coldline mcp`, with Mail's own end-to-end test through it.
- The CLI's tests share their world, a real server on a real PostgreSQL, from `tests/common`.
