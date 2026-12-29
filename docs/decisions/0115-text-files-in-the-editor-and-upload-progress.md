# 0115: Text files in the editor, and upload progress

- **Date:** 2026-11-23
- **Status:** Decided. Aaron chose that `.txt` and `.md` files are edited in Docs' editor and saved as versions, and that uploads show as items in their folder with their progress. Claude decided the rest, as delegated.
- **Spec sections:** 8.4
- **Plan:** Phase 2, with step 15. These came from Aaron's use of Docs on the box.

## Question

Aaron reported two problems with Docs:

- A text file opened in the viewer, which shows no preview of it. Plain text and Markdown are text that people write, so they should be editable in Coldline.
- When files are dropped on a folder, nothing shows that they are uploading. A large file takes many seconds, and the person cannot tell if the drop worked.

This raises these questions:

- How does a text file open, how is it saved, and what happens when two people change it?
- What is lost when Markdown goes through Coldline Rich Text, and how is the person told?
- Where does an edit wait before it is sent, and what happens offline?
- How do uploads show in a folder?

## Decision

### Text and Markdown files

- **Which files.** A file is edited as text when its type is `text/plain`, `text/markdown` or `text/x-markdown`, or its name ends in `.txt`, `.md` or `.markdown`. Other files, CSV among them, still open in the viewer. The client core decides (`text_format`), and the app asks the same question in TypeScript.
- **How it opens.** Opening the file in Docs shows it in the document editor, with its folders above it and Open in its Mac app:
  - **Markdown** is read with the importer from decision 0111. It shows formatted, with the formatting bar.
  - **Plain text** becomes a paragraph for each line, and an empty paragraph for an empty line. It has no formatting bar.
  - A file of more than 4 MiB, a file that is not UTF-8, or one past the document's limits, is not edited. Docs says why and shows the viewer.
- **How it saves.** One second after typing stops, and when the editor loses focus or closes, the content is saved as a **new version of the same file**:
  - Markdown is written with the exporter from decision 0111.
  - Plain text is written as one line for each block. Formatting is left out, and spaces are kept.
  - The header says "Saving…", then "Saved". Offline, it says the change is saved on this Mac and uploads when the Mac is online.
  - A save whose content is the same as the version it builds on makes no version.
- **One person edits at a time.** This device remembers the version that an edit builds on. If someone else uploads a newer version, the next save is refused and nothing is uploaded. The editor says that someone saved a newer version, stops editing, and offers Reload. While this device's own edit is on its way, a newer edit replaces it, and the replaced upload is cancelled on the server. Version history keeps every version, as for any file.
- **What Markdown loses.** A document cannot hold everything in Markdown. When a file has any of these, the editor says before the first change that saving changes some of the Markdown. Editing starts only after the person chooses Edit Anyway.
  - raw HTML other than the simple tags that the importer reads (bold, italic, underline, strikethrough and line breaks);
  - footnotes, task-list boxes, maths, definition lists and front matter;
  - heading attributes and callouts (`> [!NOTE]`);
  - pictures from other places;
  - links that the format does not allow.
  
  `coldline_formats::markdown::unkept` finds these, with all of pulldown-cmark's extensions on.
- **Where an edit waits.** The edited content is sealed in the encrypted cache (spec 5.11), as version 0 of the file. The server never gives this number to a version. It stays there until its upload is sent, and is then removed. It is never written to disk as a plain file. An upload can now be an **edit**, which is a new version whose content is read from the cache, as a file being attached is. The local database gains an `edit` flag on uploads and a `text_edits` table: the version each edit builds on, that version's SHA-256, and the name and type to save under.
- **When the upload finishes,** the server's reply names the version that it made. The device keeps it, so that the next edit builds on it.

### Upload progress

- **Each file appears in its folder at once.** A file that is dropped or chosen with Upload is shown in the open folder as an item, after the folder's own items.
  - It is greyed, with a thin bar under its name that shows how much the server has.
  - This shows in the list, icons and columns views.
- **When it arrives,** the item is replaced by the file itself.
- **If it fails,** the item says "Couldn't upload" and shows Try Again, as the Finder does. Its menu offers Try Uploading Again and Stop Uploading. Opening an item that is still uploading does nothing.
- These items come from the client core's live list of uploads. New files are shown in the folder that they go into. New versions and attachments are not shown, because their file is already in the folder.

## Why

- **Versions of the same file, not a document made from it,** because the file stays what it was: a `.md` in the repository that other tools read. The history is the file's own version history.
- **One editor at a time, not live collaboration,** because a file is bytes that are replaced whole. Collaboration needs the CRDT that documents have. To make a text file a collaborative document is a different feature. Refusing a save over a newer version means that nothing is overwritten without the person being told.
- **A warning before the first change, not on each save,** because the loss happens on the first save, and the person must agree to it before then. Files without such Markdown show no warning.
- **The cache, not a temporary file,** because spec 5.11 keeps file content sealed on the device. A plain copy in a temporary folder would remain after a crash.
- **Items in the folder, not a separate list of transfers,** because that is where the person looks after a drop, and the Finder does the same.

## Consequences

- The local database migrates to version 16 on the first start.
- Typing makes a version after each pause, so a long session of editing makes many versions. Versions are cheap, and content that is not changed makes none. Named versions and merging versions are for later, if people need them.
- A text file can be open in its Mac app and in Docs at the same time. A copy saved in the Mac app is offered as a new version, as before, without this check. Once it is uploaded, Docs refuses its next save and offers Reload.
