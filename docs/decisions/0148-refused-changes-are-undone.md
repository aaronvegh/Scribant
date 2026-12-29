# 0148: Refused changes are undone, not listed

- **Date:** 2026-12-02
- **Status:** Decided by Aaron on 2026-12-02: the list of refused changes goes, what the person wrote keeps its "Not sent" mark in place, and anything else refused is undone. Claude chose how to build it, which Aaron delegates.
- **Spec sections:** 5.7, 9.4, 9.6
- **Replaces:** the refused changes' banner and sheet of [0044](0044-shell-and-org-switcher.md)
- **Builds on:** [0017](0017-client-core-and-mac-app.md), [0054](0054-message-windows-and-queued-actions.md), [0145](0145-reading-reads-its-notifications.md)

## Question

Since 0044, every change the server refused waited in the outbox, and a banner under the bar said how many there were. Review opened a sheet that listed each one, with Keep mine for a conflict and Discard. The org switcher's status line counted them as well.

Most refused changes are things the person never thinks of as changes: a read mark, a star, a notification marked read, a move. Before 0145, the app marked notifications about deleted things read, and the server refused each mark. Aaron's phone then showed "500 changes refused". The count meant nothing to him, and nothing he could do in the sheet would help.

Aaron: "This whole mechanism, or showing 'refused changes', is entirely unacceptable as a thing to show a user. It carries zero meaning to the user. We shouldn't have it, period."

## Decision

There is no banner, sheet or count of refused changes anywhere in the app.

- **What the person wrote keeps its refusal, where it is.** A message posted in Chat (`message.post`), mail sent (`mail.send`) and an issue filed (`issue.file`) stay marked "Not sent", with the reason, in the conversation, the mailbox or the issue list, as they already were. The person sends it again or deletes it there. A text file saved in Docs already shows its own refusal in its editor.
- **Anything else refused is undone.** The core deletes the refused change from the outbox, with every change built on it, so the server's version shows again. For example, a mark not made comes back unread, and a conversation not moved goes back to where it was. This includes conflicts: the other person's change, which the server took first, stands.
- **The core says what it undid.** It logs each undone change with `tracing` (its object, its operation and why the server refused it). It raises `Change::Undone` with the same details, which no screen shows. It also keeps the last 256 for `Account::take_undone`.
- **A caller with no screen still says why.** The `coldline` CLI, its MCP server and the fixtures wait for the server's answer as before. When the core has undone their change, they take the reason from `take_undone` and fail with it, as they failed on a refused entry before. The integration tests check the server's reasons the same way.
- **At start-up,** the core undoes the refusals that an older app kept. So the 500 on Aaron's phone go at the next launch.

Since a conflict is never kept, nothing can send one again on top of the current version. Keep mine goes, and with it the core's `resend` and the app's `resend` command. `AccountView.refused`, which only the switcher's status read, goes too.

## Why

- **The person sees a refusal only where they can act on it.** Something they wrote and meant to send should not vanish without a word, so it stays "Not sent" in its place, as in Messages or Mail. A mark, a star or a move refused by the server is better undone: the screen shows the truth again, and the person can do it again if they still want to.
- **The core decides, not each screen.** Undoing in the core, after each batch and at start-up, keeps the outbox from filling with what no screen shows, whatever app or window made the change.
- **The log and the event keep it visible to the people who build Coldline.** A refusal is still a sign that something is wrong, as the loop fixed in 0145 was, and the log says so.

## Consequences

- `LocalStore::drop_unshown_refusals` deletes refused entries that are not shown in place, and the engine's `undo_unshown_refusals` runs it after each batch's answers and when an account starts. The store's unit test `only_what_the_person_wrote_keeps_its_refusal` and the integration test `a_conflict_is_undone_and_the_server_version_shows` check it.
- The mail, annotation, search and ticket integration tests, and the CLI's admin and MCP tests, read the server's reasons from `take_undone`.
- A refused entry names no file still uploading, so dropping one never orphans an upload.
- `Refused.tsx`, its strings and its styles are removed, as is the switcher's "N changes refused".
