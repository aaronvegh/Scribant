# 0080: Mail's Trash, and acting on the list

- **Date:** 2026-11-18
- **Status:** Decided. Aaron asked for a right-click menu on the list's rows, dragging them to folders, and choosing several rows as on a Mac, with Delete. He chose a Trash for Delete. Claude made the technical choices, which Aaron delegates.
- **Spec sections:** 8.3, 9.2
- **Changes:** [0066](0066-mail-app-and-messaging.md), [0069](0069-the-mail-ui.md)

## Question

Mail's list (decision 0069) opened one conversation at a time. Everything else was done from the open conversation's toolbar. Mail had no Delete: decision 0066 says mail is never recalled or changed once sent, so a recipient could only archive it. The spec does not say:

- what Delete means for mail;
- how several conversations are chosen and acted on;
- what a right-click on a row offers;
- where rows can be dragged.

## Decision

### Delete and the Trash

- **Delete moves mail to the person's Trash,** a list every mailbox has, after Archive. Aaron chose it over making Delete another word for Archive.
  - It is a filing, like the Archive: `mail.file` with the folder `trash`. It is the person's own annotation, so nobody else's mail changes.
  - What is in the Trash shows only there, not in Starred or under a label.
  - Move to Inbox, or to anywhere else, takes it out again.
- **Deleting from the Trash, or emptying it, is for good, for that person.** It files the mail as `deleted`, which no list, conversation or count shows them again.
  - The sender and the other recipients keep their copies. Mail is still never recalled (decision 0066).
  - Both ask first, since nothing brings it back.
  - A new reply in the conversation still arrives, on its own.
- **A rule may file in the Trash,** as Mac mail's rules can delete. A rule can't delete for good.
- Claude's client (decision 0063) can move mail to the Trash and read it. Only the person empties it.

### Choosing and acting on rows

- **Rows are chosen as in a Mac list.** A click chooses one. ⌘-click adds or removes one. ⇧-click and ⇧-arrow choose a run. ⌘A chooses all.
  - With one chosen, it opens beside the list as before. With several, the reading pane says how many are chosen.
- **A right-click offers what can be done to what is chosen,** as Mac mail does. A right-click on a row not chosen chooses it, and acts on it alone.
  - For one conversation: Reply, Reply all and Forward.
  - For any number: Mark read or Mark unread, Star or Unstar, Move to (Inbox, Archive, a folder), Labels, Archive and Delete.
  - In the Trash, Delete becomes Delete permanently.
  - The menu is the app's own, shown at the pointer. A row is not text, so the native menu (decision 0047) has nothing to offer there.
- **The Delete key deletes what is chosen,** while the list has focus.
- **After Archive, Move or Delete, the next row is chosen,** or the one before it at the end, as Mac mail does.
- **Chosen rows can be dragged onto the mailbox's lists:**
  - onto the Inbox, Archive, Trash or a folder, to move them there;
  - onto a label, to label them.

  Only rows from the person's own mailbox can be dragged. Starred and Sent are what mail is, not where it is, and Drafts holds no mail, so nothing drops there.
- **Each action applies to the whole conversation,** as the open conversation's own actions do. Filing, deleting and marking read act on every item the device holds. A star or a label goes on the newest item and comes off every item. Each row carries its conversation's item ids for this.
- **The reader gains a Delete button** beside Archive. In the Trash it deletes for good, after asking.

## Why

- **A Trash rather than Delete-as-Archive:** Aaron chose it. Mail that behaves like mail lets the person clear what they don't want, and take it back if they change their mind.
- **A filing, not a new kind of mark:** the Archive already works this way, offline and on every device, and the server only needed to accept two more folder names.
- **Deleting for good only hides mail.** A recipient doesn't own the item, and the sender's copy must stay (8.3).
- **React Aria's grid** already chooses rows the Mac way, from the mouse and the keyboard, and announces it. Its drag and drop is the one the app bar's tabs use, beside the window's native file drops.

## Consequences

- **Server:** `coldline-mail`'s `mail.file` accepts `trash` and `deleted`, and a rule accepts `trash`. `coldline-plugin-host`'s Mail tests cover both. The server must be updated for Delete to work.
- **Client core:**
  - `MailFolder::Trash`;
  - the Archive, Starred and labels leave out the Trash;
  - mail the person deleted from the Trash is left out of everything;
  - each list row carries its conversation's item ids.
  - Home (decision 0078) leaves out what is in the Trash: it waits on nobody, and is no longer kept starred.

  `tests/mail.rs` covers Delete, emptying and a new reply afterwards.
- **UI:**
  - `ContextMenu`, a menu at the pointer;
  - the list's choosing, menu, Delete, dragging and Empty Trash;
  - the Trash in the mailboxes, which take drops;
  - the reader's Delete.

  Stories cover them. Unit tests cover where rows drop.
- Spec 8.3 records it.

## Changed 2026-11-19

Aaron found four faults in daily use. Claude made the fixes, which Aaron delegates.

- **Dragging rows onto a list did nothing in the app.** React Aria's drag and drop is HTML drag and drop. In the app, Tauri's handler for files dropped from Finder (decision 0076) takes every drag over the window, so the web view never hears a drag that starts in the page. No story dragged rows, so nothing caught it; one does now.
  - A drag of rows is now the list's own, by pointer (`packages/ui/src/mail/drag.tsx`). It starts once the pointer moves a few points from a row, and Escape cancels it.
  - It carries the chosen rows, or the row alone if it is not chosen. A press on one of several chosen rows waits, as a Mac list does, so that all of them can be dragged; released without moving, it chooses that row alone.
  - A label beside the pointer names what is dragged. The list under the pointer is marked while it would take the rows, and only then does a release drop them.
  - The app bar's tabs still use React Aria's drag and drop, which works from the keyboard. Dragging them with the mouse in the app has the same fault and needs the same kind of fix.
- **⇧-click chose only the row clicked.** The list was given back what it chose as a plain list of ids, which loses the row a run starts from. It is now given back React Aria's own record while that still matches.
- **Mark as Unread missed a conversation whose newest item the person wrote.** It marked that item, and what a person wrote is always read. It now marks the newest item someone else wrote. Each row carries that item's id as `received`.
- **Opening a conversation marked it read only once no other change to its items was on its way.** If the person had just marked it unread from the list, or another change was slow, the conversation stayed unread. Opening it now marks every unread item read at once, since opening reads it. Each item is marked once per opening, so marking it unread while it is open holds.

