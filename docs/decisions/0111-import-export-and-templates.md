# 0111: Import, export and templates

- **Date:** 2026-11-22
- **Status:** Decided. Aaron chose how templates are kept (a Templates folder in each space, which those who may edit the space add to) and that a few are built in. Claude decided the rest, as Aaron delegated.
- **Spec sections:** 6.1, 8.4
- **Plan:** Phase 2 step 13

## Question

Spec 8.4 says documents are imported from DOCX and Markdown, exported to PDF, DOCX and Markdown, and have "templates for each space". Step 13 is done "when round trips keep what Coldline Rich Text holds, and both importers are fuzzed". That raises these questions:

- What reads and writes the formats, and where does it run?
- How does a Word file hold what Word has no element for, so that a document round trips?
- Where is a PDF made?
- Where do a space's templates live, who adds them, and which are built in?
- How does a document made on a device, from a template or a file, get its content to the server?

## Decision

### The converters: `coldline-formats`

- **A new crate, `coldline-formats`,** converts Coldline Rich Text (spec 8.1) to and from the formats people bring and take away. The client core imports and exports with it; the server uses it for PDFs. Both readers take untrusted files: nothing panics on bad input, and both are fuzzed (`crates/coldline-formats/fuzz`, targets `markdown` and `docx`, seeded with real files, in `scripts/fuzz.sh`).
- **Markdown moves here from the client core,** which re-exports it. Chat's and Claude's tools keep `to_rich_text` and `to_markdown` (decision 0063). Documents gain `import` and `export`, which round trip everything Markdown can hold:
  - mentions as `coldline:user/<id>`, `coldline:group/<id>`, `coldline:here` and `coldline:channel` links, and images as `![alt](coldline:<file>)`;
  - marks Markdown cannot nest written as `<u>`, `<b>`, `<i>` and `<s>`, and breaks as `<br>`; these tags are read only in a document, never in a message;
  - spaces at a run's edges as `&#32;`, a heading's closing `#` escaped, rules as `___`, and an empty list item as `- <p></p>`.
- **DOCX is our own, on `quick-xml` and `zip`** (both MIT, both on `deny.toml`'s list). No crate passed `cargo deny` and held what we need: those that read Word files ignore numbering and merged cells, and those that write them cannot read. Running LibreOffice for every import was the fallback the plan named. It was not needed, and it would have made import an online-only server job.
  - **Export** writes a file Word, Pages and LibreOffice open as their own: styles of its own (headings, Quote, Code, list numbering), US Letter, Calibri and Courier New, images sized from their pixels, and fixed zip timestamps, so the same document gives the same bytes.
  - **What Word has no element for** is written so that Word keeps it when the file is edited and saved. Quotes, lists and code blocks are each a hidden content control (`w:sdt`, tag `coldline:blockquote`, `coldline:bulletList`, `coldline:orderedList` or `coldline:codeBlock[:language]`) around paragraphs styled and numbered as Word's own. A mention is a link to its `coldline:` target whose words are `@` and its label. A header cell outside the repeated header rows is marked as the table's first column (`cnfStyle`). A hidden paragraph follows a table that ends a cell or the document, as Word requires.
  - **Import** reads those back exactly. It also reads documents made elsewhere:
    - headings by style (through `basedOn`) or outline level, and quotes and code by style;
    - lists by numbering, continuing numbers across a list that a paragraph splits;
    - links, and `HYPERLINK` fields;
    - tracked insertions (deletions are left out), with hidden text skipped;
    - tables with merged cells;
    - images in PNG, JPEG, GIF or WebP, by their bytes.

    Text boxes, footnotes, comments, headers and footers are not read.
  - **A Word file is untrusted.** Before anything is read, it is checked against these limits:
    - 128 MiB and 10,000 parts in all, and 64 MiB for each XML part, read through a limit whatever the zip claims;
    - images of 32 MiB each, 256 MiB together and 1,000 in all;
    - XML nested at most 256 deep, with at most four million nodes;
    - entities other than XML's own never expanded.

    The document made is checked against the format's limits for documents, 2,000,000 characters and 400,000 nodes (`rich_text::validate_document`).
- **A LibreOffice round trip was tried** in the converter's image. LibreOffice drops block content controls when it saves. A document it re-saves still imports with its headings, lists, quotes as quotes (by style), code (by style), tables and images. It loses two things: a list nested in a quote comes back outside the quote, and a code block loses its language.

### A document's content as Rich Text

- `coldline-docs` reads a document's Yjs fragment as Coldline Rich Text, as the editor's binding lays it out (`Document::rich_text`). It writes Rich Text into a new document's first update (`update_from_rich_text`).
- What is exported is the document as people read it. Comment marks and waiting suggested insertions are left out. Suggested deletions are kept, since until someone accepts one the words are still in the document.

### Exporting

- **Markdown and Word are made on the device,** from what it holds, brought up to date first when online, so they work offline too. A Word file carries the images the device holds or can fetch; an image it cannot have is written as its description.
- **A PDF is made by the server** (`Files.exportPdf`). The server reads the document as the user, which needs `view`, and writes it as a Word file. It includes only the images whose files that user may view; any other image is written as its description. It sends the file to the preview converter, where Office files are opened (decision 0110), and keeps the reply only if it starts as a PDF does. The PDF goes back to the client's sink in parts of at most 512 KiB. A server with no converter refuses.

### Importing

- **A file is read on the device,** offline too. The document is made through the outbox, as any object is.
- **A Word file's images become files** in the same container as the document. Each is named after the document (`Launch plan 1.png`). Its id is chosen on the device, so the document names it at once, and it shows from the cache while it uploads. An upload with a chosen id may now go into a named container, as well as into the org's Attachments container (decision 0076).
- A Markdown file is at most 16 MiB of UTF-8, and a leading byte-order mark is dropped.

### Templates

- **Each space has one Templates container,** `coldline.docs.templates`. The store makes it the first time anyone who can see the space asks (`Files.templates`), under a lock on the space's row, so two requests made at the same time make one.
  - It inherits the space's access, so everyone in the space sees the templates.
  - Adding to it takes `edit` on it. Its type names `edit` as the verb that creates its documents and files (`capabilities.create`, which gains `edit` beside `comment`). So Contributors, who may create in the space, add no template, and nobody moves one in without `edit`.
  - Whoever caused it to be made gets no rights for it (`author_grant = false`), and the space's owner owns it.
  - Its `space` is a system field, so nobody makes one with a create. It goes with its space, and is never moved or trashed on its own.
- **Any document in it is offered** under New from template, with the built-in starters after them.
- **Three starters are built in:** meeting notes, a project brief and a specification. Each is a Markdown file in the client core, kept in a folder per locale (`starters/<locale>/`). The core gives each starter's name, and clients show the name in the user's language. A starter's content is in the user's language where there is a file for it, and otherwise in English. Only English exists now.
- **Making a document from a template** reads the template as the device holds it, brought up to date first when online. So a starter, or a template the device has, works offline. Images in a template keep naming the template's files, which everyone in the space can see.

### A new document's content reaches the server

- A document made on the device with content keeps that content as its first edit, before the create goes in the outbox. Once the server answers the create, a document session sends the content. Offline, it waits for the next connection. A session opened before the create is answered fails and is tried again when the answer comes.
- To bring a document up to date, the core opens a session and waits until the device holds everything in the server's state vector (`Document::holds`), for up to a minute.

## Why

- **Our own DOCX code rather than LibreOffice for import and export,** because import and export should work offline, on the device, like the rest of the client. A Word file is a zip of XML, which `quick-xml` and `zip` read with limits we set. LibreOffice stays where it is needed: making the PDF, which no Rust crate does well.
- **Hidden content controls** for what Word lacks, because Word keeps them through an edit and a save, and they show nothing. Custom XML parts or comments would be lost, or would show.
- **The PDF on the server,** because the converter is already there, sandboxed, for previews. Reading the document as the user keeps the PDF to what they may see.
- **A container of its own for templates, made on demand,** following My files and Attachments. Spaces made before this step get theirs the same way as new ones, and the store keeps the rules however a client calls.
- **`edit` to add a template,** as Aaron chose: templates shape what everyone in the space writes.
- **Starters in the client,** because they are part of the product, like its strings, not data an org owns.

## Consequences

- New crate `coldline-formats` (spec 6.1), with its fuzz crate. New workspace dependencies: `quick-xml` 0.42 and `zip` 9 (deflate only).
- `coldline-model`: the type `coldline.docs.templates`; documents and files may sit in it; `CreateVerb::Edit`; `rich_text::validate_document` and its limits.
- `coldline-authz`: `edit` as a create verb, with the property `creating_takes_the_parents_create_verb` extended to cover it.
- `coldline-store`: `templates`, `file_content` and `StoreError::Templates`.
- `coldline-files`: `Files::document_pdf`.
- The protocol: `Files.templates`, `Files.exportPdf` and `ByteSink`.
- `coldline-docs`: `Document::rich_text`, `update_from_rich_text` and `Document::holds`.
- The client core: the `exchange` module, with `create_document`, `create_from_template`, `templates`, `templates_folder`, `import_document` and `export_document`. Its local database gains migration 14, so that an upload may name both a container and a chosen id.
- Tests:
  - the formats' round-trip properties, and their example tests;
  - `coldline-files/tests/templates.rs`, against PostgreSQL: the Templates container's rules, and a PDF made with only the images its reader may see;
  - `coldline-client-core/tests/exchange.rs`: across three devices, a Word file imported offline reaches the server whole, exports again as Markdown, Word and PDF, and a template a contributor finds makes a document.
- The Mac app (step 14) shows all of this: New from template, Import, and the file menu's Export.
