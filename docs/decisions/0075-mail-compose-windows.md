# 0075: Mail is written in a window of its own

- **Date:** 2026-11-18
- **Status:** Decided. Aaron asked for the window and the question on closing; Claude chose how to build them, which Aaron delegates.
- **Spec sections:** 8.3, 9.2

## Question

In Aaron's review of the Mac app, Mail's composer was a sheet over Mail, and it looked like a web form: boxed, labelled fields above the words. Closing it saved a draft without asking. Aaron asked for:

- the composer in a new window, as in a Mac mail app;
- a window that looks like a real composer;
- on closing it with content, a question: save the draft, or delete it.

Spec 8.3 says what mail holds, and decision 0069 placed the composer in a sheet. Neither says how the window is made, how it gets its draft, or what closing does.

## Decision

- **Each piece of mail is written in a window of its own.** New Message (⌘N), Reply, Reply All and Forward open one. So does opening a draft from Drafts. A draft that is already open is brought forward, not opened twice. The reply at the foot of a conversation stays where it is.
- **The draft carries the mail to the window.** Mail keeps the mail as a draft first, then opens `compose.html` on that draft's id. The window loads the draft through the drafts live query, and keeps it as the person writes. The draft is also what keeps the mail if the app stops.
- **The window is laid out as Mac mail lays it out.**
  - A toolbar is the window's title bar, with the traffic lights at its start. It holds the title, the formatting toggle, templates, the mail's options and Send, with Send's menu for sending later.
  - The title is the subject once there is one. Until then it is New Message, Reply or Forward. The window's own title follows it, so the Window menu names it.
  - Under the toolbar is one unframed line each, divided by hairlines: To (with Cc and Bcc when asked for), Subject, and From when there is more than one mailbox.
  - The words fill the rest of the window.
  - Importance, a time to respond by and asking for approval move into an Options popover. The button shows when any of them is set.
- **Closing asks, as Mac mail does.** The window's close button and ⌘W tell the page rather than closing the window. Then:
  - if anything was changed and the mail holds anything, a native alert asks **Save Draft**, **Delete** or **Cancel**;
  - if it was changed and is now empty, it is deleted;
  - if it was not changed, a draft made for this window goes with it, and a draft opened from Drafts stays.
- **The window closes only when its mail is safe.** Saves, the send and the delete run in order. A failure keeps the window open, with a banner saying why.
- **The Rust side keeps the windows apart.**
  - A compose window's label is `compose-` followed by the draft's id. The id is checked to be hex and hyphens, so it is safe in the label and the address.
  - Only a compose window may ask the question or close itself this way.
  - The alert is `tauri-plugin-dialog`'s, without its default features: it is MIT or Apache-2.0, and it adds no new licence.

## Why

- **A window is what a Mac app does.** Aaron asked for the app to feel native (decision 0073). Apple Mail writes each message in its own window. You can move the window aside, keep several open, and read the mail you are answering beside them.
- **The draft is the right way to pass mail between windows.** It already follows the person's devices. Passing the mail in the address or in an event would need a second path, and that path would lose the mail if the app stopped.
- **Unframed lines are what a mail window has.** Boxed, labelled fields are a form. A mail window has rows of "To:" and "Subject:" with a hairline under each.
- **A native alert asks the question as the Mac asks it.** It is modal to the window, and it has the system's buttons and keys.

## Consequences

- `MailCompose` in `@coldline/ui` is now the whole of a compose window, and no longer a sheet. `RecipientField` and `Composer` each have a variant for it: `row` and `document`.
- The client has a third page, `compose.html`, with the `compose-*` windows in its capabilities. The toolbar may drag the window.
- New mail is saved as a draft when its window opens. It goes when the window is closed unchanged.
- Later: a Send item in the menu bar while a compose window is focused. Attachments in the window come with the attachments work.

## Changed 2026-11-19

Aaron asked for Drafts to work as Mac mail's do: a click on a draft shows it in the reading pane, and a double-click opens it to write.

- **A chosen draft shows in the reading pane:** its subject, who it is to, its words and its files, below a note saying it is a draft and when it was saved, or when it is scheduled to send.
- **Edit, a double-click or Return opens the draft** in its compose window, as a click did before.
- The list chooses one draft at a time, as React Aria's grid does for mail rows. Return is the grid's action, the same as a double-click.

