# 0076: Attachments in Chat and Mail

- **Date:** 2026-11-18
- **Status:** Decided. Aaron asked for attachments (Attach, paste, and dropping files from Finder) in Chat and Mail; Claude made the technical choices, which Aaron delegates.
- **Spec sections:** 4.5, 5.9, 5.11, 8.1, 8.2, 8.3, 8.4, 9.2

## Question

Phase 1 step 6 built the file service: uploads that resume, sealed blobs, thumbnails, and grants that follow attachment links (decision 0031). Chat and Mail were built in steps 13 and 16 without attachments, so nothing in either app uses it. In Aaron's review, dropping an image on a message did nothing.

The spec says attachments are links to file objects. Recipients get Viewer through them when the sender has `share` on the file; otherwise the send is blocked, and the sender is told (4.5, 8.1). It does not say:

- where an attachment's file lives before it is attached;
- how a message and its links are kept together, so that a refused attachment never leaves a message posted without it;
- how a message waits for an upload that has not finished;
- how files are shown in the apps, and opened.

Today a file can only live in a space. Everyone who can see the space would then see the file, even one sent in a direct message.

## Decision

### Where files live

- **The org has an Attachments container,** `coldline.attachments`, one per org. It is a fixed container like Direct and Mail (decisions 0052, 0065): made the first time it is asked for, beside the spaces in the root.
  - Grants never reach it.
  - Every active member may view it, and may create a file in it, and nothing else. This is `coldline-authz`'s rule for fixed containers, with a file as this container's one child type.
- **A file there is its uploader's alone until it is attached.** They own it, so they hold Owner and may share it. Attaching it gives everyone who can view the message Viewer, through the link (decision 0031). Removing the attachment, or losing access to the message, takes that away.
- The **My files** space of spec 8.4 stays with the Files app. Attachments are a different thing: files held for the messages they are attached to, not a place a person keeps files.

### Uploading

- **The client chooses a new file's id,** as it chooses a message's. `beginUpload` takes the id. The file is made with that id when the upload finishes.
  - The id must be a v7 id that no object has. While an upload claims it, nobody else may claim it, and its uploader may not begin a second upload of it. A claim of theirs whose upload has lapsed is released.
- So a message can name its files before their uploads finish. The client puts the file's content into its encrypted cache as it queues the upload, so an image shows at once, offline too.

### Attaching

- **Every file a body names is attached to it.** That is the store's rule, for every type: a file in a `file` field, or an image in rich text.
  - On create, the store links each such file to the new object with an `attachment` link.
  - On an edit, it links the files the body now names that it did not before, and unlinks the ones it no longer names.
  - Attachments to files the body never named are left alone.
  - So Chat, Mail and any later app get attachments with no code of their own, and a body is never stored naming a file its readers cannot open.
- **The object and its links are made in one transaction.** A file the writer may not share refuses the whole write, with `NotShareable`, which names the file: "“plan.pdf” cannot be attached: attaching a file takes `share` on it". Nothing is posted. A file the writer cannot see at all is refused as any reference to it is (decision 0027).
- **Messages and mail items have an `attachments` field:** a list of at most 20 files.
  - Chat's `message.post` and `message.edit`, and `draft.save`, take `attachments`: a list of file ids. An edit without it leaves the attachments as they are, and an empty list removes them all.
  - Mail's send and its drafts take `attachments` too.
  - Images in the body are attached as well, and are not counted in the 20.
- **Forwarding by hand** keeps the original's files only if the forwarder may share them (changed by [0077](0077-a-forward-carries-its-attachments.md)). A recipient holds Viewer, not `share`, so they cannot pass on someone else's file. The send is refused with the file's name, and the forwarder can remove it and send. This is spec 4.5's rule, kept as it is.
- **Automatic forwarding** (decision 0067) sends the words without the files: no attachments, and the images taken out of the body. It runs as the person and must not fail, and they hold only Viewer on another person's files.
  - Changed by [0077](0077-a-forward-carries-its-attachments.md): a forward, by hand or automatic, carries the original's files, which the forwarder may pass on without `share`.

### Waiting for uploads

- **A post waits in the outbox until its files are uploaded.** It is sent once every file it attaches has finished. Later changes to the same conversation wait behind it, to keep their order, and so does any change that names it, such as a draft replying to mail held for its file. Other conversations go on.
- **An upload that fails holds its post.** The message shows as not sent, saying which file stopped. The person can try the upload again, or discard the message.
- Finishing an upload wakes the outbox.

### What the apps show

- **Messages and mail items carry their attachments:** each file's id, name, media type, size, and whether it has a thumbnail, with its width and height. A file the reader cannot view is shown as restricted, as spec 4.5 says.
- **Chat:** attachments sit in a row above the words in the composer, as chips with a progress bar. They are sent with the message, and shown under its text: images as thumbnails, other files as chips with an icon, name and size.
- **Mail:** an image is placed in the words at the caret, as Mac mail does. Other files sit in a row under the fields, and in the reader at the end of the item.
- **Adding files:**
  - an Attach button (paperclip) in both composers, and **⇧⌘A** in Mail, Apple Mail's key, which opens the system's file panel;
  - **dropping files from Finder** on a composer, or on a conversation or compose window;
  - **pasting** an image or a file.
  - Tauri hands over a drop's file paths, and the web view never reads the files itself.
- **Opening a file:**
  - pressing an image shows it larger;
  - **Open** writes a plain copy into a private temporary folder of the app's and opens it in the file's default app; the folder is emptied when Coldline starts and quits;
  - **Save As…** asks where, in the system's save panel.
  - Both check the content's hash first, as every read from the cache does (decision 0031).

## Why

- **One container, under the rule fixed containers already have.** A file has to be somewhere. A space would show it to the space. A per-person container would need making for everyone, and a place in every list of containers. The Attachments container is private by construction: no grants reach it, and only the uploader owns what is in it. Its rule is the one Direct and Mail use, so `coldline-authz`'s reference model gains a line, not a concept.
- **Client-chosen ids** are what let a message be written, queued and shown before its files arrive, and sent offline. Message ids already work this way, and the store refuses an id that is taken.
- **One transaction** keeps spec 4.5's promise exactly: either the recipients can open everything the message names, or the message is not posted.
- **A rule in the store, not in each app.** Images in rich text and `file` fields already name files as references (decision 0027), checked as the body is written. Attaching what they name in the same place means no app can forget it, and an edit cannot leave a reader holding a file the message no longer shows. The alternative, an `attachments` list passed beside the body to an SDK call, would need every app to keep the two in step.
- **Images in the body are attachments,** or the people the message is sent to could not see them.
- **Waiting per conversation** keeps order where it matters, without one large upload holding up every other conversation.
- **A plain copy only to open the file** is the least spec 5.11 allows. Another app cannot read the encrypted cache, so the copy is made only when asked, kept in the app's own temporary folder, and removed.

## Consequences

- **Model:**
  - the built-in type `coldline.attachments`;
  - `coldline.files.file` may also have it as a parent;
  - `coldline-authz` allows creating a file in it, in the decision and in the reference model its property tests check.
- **Store:**
  - `orgs.attachments_id`;
  - `uploads.new_file_id`, unique per org while an upload claims it;
  - `Store::attachments_container`;
  - creating and updating any object attach the files its body names, and `StoreError::NotShareable` refuses a file the writer may not share.
- **Protocol:**
  - `beginUpload` gains `newFile`, and `Upload` reports it;
  - `Files.attachments` returns the container, making it if needed.
- **SDK:** `input::optional_ids`, to read a list of ids that may be absent.
- **Chat and Mail:** an `attachments` field on messages, mail items and their drafts, taken by their actions.
- **Client core:**
  - a file to attach is given its id on this device, and sealed into the cache whole as it is attached; its upload reads it from there, so the source may change or go, and a pasted image is never on disk in the clear. The cache keeps it until it is uploaded;
  - the outbox holds any change whose content names a file still uploading, and later changes about the same message or conversation behind it, or whose content names it (a reply's draft to held mail would otherwise reach the server first and be refused). A held change may be discarded, which cancels the uploads only it named; an upload a waiting change names cannot be cancelled;
  - views carry attachments: from the synced file, else from its upload, with progress, else restricted;
  - commands to choose files, take a dropped or pasted file, and open and save one.
- **The Mac app:**
  - Rust shows the Open and Save panels and reads the files they give. A drop's paths stay in Rust under a drop id; the window is told only where the drop landed, and asks for that drop to attach it. So the web view never names a path;
  - the sandbox entitlement for files the person selects, and nothing wider.
- **UI:**
  - attachment chips and rows;
  - the composers' Attach;
  - Chat's attachments under a message;
  - Mail's attachments row and reader section;
  - stories for each.
  - As built:
    - an upload a server cannot take, because it is older than attachments, stops with "the server does not support this yet; it needs updating" instead of waiting to upload for ever; trying again works once the server is updated;
    - a file attached from disk is checked against the file as it was opened, not its path, since a folder a file provider keeps, such as iCloud Drive's Documents, touches a path while it is read. One that did change is copied again from the start, up to three times, and refused only if it keeps changing;
    - each chip and image has a ⌄ menu, also on a right-click, with Open and Save As…; pressing an image shows it larger in a sheet with the same two;
    - a drop goes to the innermost place under the pointer: a conversation or thread to its composer, Mail's reading pane to the reply at its foot, a compose window to its mail. Only drags that carry files are shown; a tab dragged in the app bar is not;
    - the reply at the foot of Mail's reading pane takes files as the compose window does;
    - a message or mail held because a file stopped uploading says “Not sent: “plan.pdf” stopped uploading.”, with Try Again and Discard;
    - a forward carries those of the original's files the forwarder can see; a restricted one is left out;
    - taking a file out of a composer cancels its upload once the draft no longer names it. An image deleted from Mail's words keeps uploading, so that Undo can bring it back; if the mail never names it again, it stays the sender's, unattached, in the Attachments container;
    - progress comes from the live list of uploads, which changes as each part is sent.
- **Built in three pieces,** each its own PR: the platform, the client core, and the UI.
