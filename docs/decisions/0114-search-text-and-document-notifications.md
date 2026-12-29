# 0114: Search text and document notifications

- **Date:** 2026-11-23
- **Status:** Decided. Aaron chose what notifies: in documents, @mentions in the words, comments that mention you, and replies in threads you wrote in; for files, shares only. Claude decided the rest, as delegated.
- **Spec sections:** 6.4, 8.4, 8.6
- **Plan:** Phase 2 step 15, the server's part. The client's part, Home and the Search column, is [0113](0113-home-and-search-across-the-apps.md).

## Question

Step 15 is done when "search, notifications and Home cover tickets, issues, documents and files", with end-to-end tests for each as its data changes, and search results that respect access. Until now, search read an object's searchable body fields only. A document's words are kept in its Yjs state, not its body. A file's text is in its content. An issue's key comes from its list, and a ticket's key is in an annotation. Decision 0110 promised file text "with step 15, from the same converter". Documents and comments had no @mentions. This raises these questions:

- What text does each kind of object add to the index, and where does it come from?
- How is a file's text read, kept and indexed, and what happens to files already stored?
- Who is told about a document, when, and by what?
- How does a person mention someone in a document's words or in a comment?

## Decision

### What search reads

The indexer reads each object's searchable fields, as before, and adds the text below. The query adds the same text to the snippets it shows. Access is checked at query time, as in decision 0035, so a result never shows to someone who cannot view it.

- **A document** adds its words and the text of its shared comments.
  - The words are its snapshot merged with the updates after it, as plain text, with mentions as their names.
  - An edit reaches the index when the document is compacted (decision 0107), which records an event on it. This is 30 seconds after the edit at most.
  - A comment reaches the index when it is posted, through its annotation's event.
  - A document whose state cannot be read is found by its title, and a warning is logged.
- **A file** adds the text of its current version. Restoring a version, or uploading a new one, changes the text.
- **An issue** adds its key, such as `BUG-142`, from its list's key and its number.
- **A mail item that is a ticket** adds the ticket's key, such as `SUPPORT-318`.

### A file's text

- The job that makes a version's preview, `thumbnail`, also reads its text. It runs one time for each version, and the first reading stands.
  - **Plain text** (`text/plain`, `text/markdown`, `text/csv` and `text/tab-separated-values`) is read by the server. It is only bytes made into a string, so it does not need the sandbox. The server reads only the start of the file.
  - **PDFs and Office files** up to 128 MiB are read by the preview converter, in the same run that draws the first page. After the picture, MuPDF writes every page's text (`mutool draw -F txt`) under the same 30-second limit. An Office file's text comes from the PDF that LibreOffice made. If the text cannot be read, the file still gets its picture. Videos and images have no text.
- **The converter's reply is now `CLR2`.** It carries the text after the PDF: a length (four bytes), then UTF-8. The server refuses `CLR1`.
  - The converter keeps at most 1 MiB of text. It reads only the start of the output, through the same plain-file checks as the picture, and decodes it leniently.
  - The server's parser refuses text that is longer than 1 MiB or that is not UTF-8. The parser is still fuzzed, and a valid reply still reads back the same.
- **The text is kept in `file_versions.text`:**
  - NULL until the text has been read;
  - empty for a file with no text;
  - at most 1 MiB, cut at a character, with NUL removed.
  - It is kept with the version. A restored version brings its text with it, and the text goes when the file is purged.
- **Recording a current version's text** records a `text_read` event on the file, with no actor. The indexer reads the file again because of this event. The file's body and its version do not change, so clients have nothing new to sync.
- **Files that were already stored** get the job again from this change's migration. Every current version whose kind has text is queued. For a file that already has its thumbnail, the job reads only the text, and keeps the picture it already has.

### Who is told

- **Mentions in a document's words.** When the edits are compacted, the store compares the mentions before and after. It tells the people who are newly mentioned, as the last editor. This works as mentions in a message do: nobody is told of their own words, nobody is told about what they cannot view, and each person's level decides. The editor is not known before compaction, and a person who types a name and removes it at once should not be told.
- **Comments.** A comment carries `mentions`, the people its text mentions (at most 20). The Docs app does the telling, through the SDK's notifications, so it now has the `notify` scope.
  - Each person mentioned is told "Mentioned you in a comment", with the start of the comment.
  - For a reply, each other person who wrote in the thread is told "Replied in a thread you're in". A person who was mentioned in the same reply is not told a second time.
  - The title is the document's title. Nobody is told of their own comment.
- **Files** tell people only when they are shared with them, as every grant already does (decision 0033).

### Mentioning someone

- In a document's words and in a comment box, typing "@" opens the people list that Chat's composer uses. The list moved into a shared module (`MentionList.tsx`) that the composer, the document editor and the comment box all use.
- Only people are offered, not groups.
- A comment box is now a one-line editor. A mention in it shows as a chip, and is kept in the comment's text as "@" and the name. The ids of the people mentioned go with the comment. Return posts the comment, except while the people list is open.

## Why

- **The words when documents are compacted, not on each keystroke,** because compaction already merges the updates and records an event. Indexing then costs one merge in each 30 seconds of editing, not one for each update. The same moment also suits mention notifications.
- **Text in PostgreSQL, rather than sealed as a blob,** because spec 6.4 says the index "can always be rebuilt from PostgreSQL and the stored files". Without kept text, a rebuild would send every file through the converter again. PostgreSQL already holds documents' words and messages in the clear. The server is trusted (spec 2), and a blob's sealing protects against the storage it is kept on, not against the server.
- **The preview job, not a job of its own,** because the converter opens the file one time for both, and a PDF made from an Office file is already there. A second job would send each file to the sandbox two times.
- **Plain text read by the server,** because turning bytes into a string parses nothing.
- **Comment notifications from the Docs app,** because the app knows threads and who wrote in them, and the store does not. The store still checks that each person can view the document, and still applies each person's level.
- **People only,** because a document's group mention would tell everyone in a group about one comment, and Docs has no `@here`.

## Consequences

- The box needs the new server **and** the new converter image together, because each refuses the other's old reply. `docker compose pull` fetches both. Until both run, the preview jobs fail and are tried again.
- The first start after the migration reads the text of every PDF, Office and plain-text file that is already stored, one file at a time.
- A comment's text holds the names as they were when it was written. The ids of the people mentioned are kept beside the text.
