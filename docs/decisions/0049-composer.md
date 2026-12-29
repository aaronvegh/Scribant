# 0049: The composer, shared by Chat and Mail

- **Date:** 2026-11-15
- **Status:** Decided. Aaron chose how formatting is shown and which key sends. He left the technical choices to Claude.
- **Spec sections:** 8.1, 9.2

## Question

Phase 1 step 12 asks for "the composer: Tiptap without collaboration, shared by Chat and Mail". Spec 8.1 says bodies are Coldline Rich Text, capped at 40,000 characters, and that people "type Markdown-style shortcuts or use the formatting bar". Spec 9.2 says the composer uses the documents' editor, so formatting behaves the same everywhere. Decision 0027 fixed the format and said the editor's schema is tested against the Rust validator. The spec does not say:

- where the formatting bar is, and whether it is always shown;
- which key sends, in Chat and in Mail;
- how the editor is held to the format, when Tiptap's own extensions add attributes the validator refuses;
- how a link is added, and how mentions are offered;
- how the length is shown near the cap.

## Decision

### Formatting: an "Aa" toggle, and a small bar on a selection (Aaron)

As in the Chat mockup, the composer is a text box with a row beneath it: the caller's actions (such as Attach), an "Aa" toggle and Send.

- **The toggle** shows the formatting bar above the text, and hides it again. The bar is a toolbar, one tab stop, with the arrow keys moving inside it, in two groups:
  - bold, italic, underline, strikethrough, code and link;
  - heading, bulleted list, numbered list, quote, code block and table.
- **Selecting text** shows a small bar above the selection with bold, italic, code and link, as in Notes and Slack.
- Each button shows whether the text at the caret has its format. Its tooltip gives its name and shortcut.
- **Markdown shortcuts** work as people type them: `**bold**`, `*italic*`, `` `code` ``, `~~strike~~`, `# ` to `### `, `- `, `1. `, `> `, three backticks with an optional language, and `---`.

### Sending: Enter in Chat, ⌘Enter in Mail (Aaron)

The composer takes the key that sends as a prop, `sendKey`.

| | Chat (`enter`) | Mail (`modEnter`) |
| --- | --- | --- |
| Enter | Sends | A new paragraph |
| Shift+Enter | A line break | A line break |
| ⌘Enter | Sends | Sends |

In Chat, Enter does not send:

- in a list or a code block, where it goes on as it does in documents (a new item, a new line). An empty list item ends the list, as usual. ⌘Enter sends from anywhere.
- while an input method is composing, such as Japanese kana to kanji, so that Enter confirms the text as the person expects.
- while the mention list is open, where it chooses the mention.

Send is off while the composer is empty or over the cap. When the caller's `onSend` returns `false`, the text stays; otherwise the composer empties.

### The schema is the format, narrowed extension by extension

`richTextExtensions()` builds the editor from Tiptap's extensions, each narrowed to exactly the attributes Coldline Rich Text has:

- a link keeps only `href`, not Tiptap's `target`, `rel` and `class`;
- an ordered list keeps only `start`, not `type`;
- a table cell or header keeps only `colspan` and `rowspan`, not `colwidth`, so columns are not resized by hand;
- a mention has `kind`, `id` and `label`;
- an image is Coldline's own inline node, with `file` and `alt`. It is drawn from the file through the app and never from a web address, so a pasted web image is not kept.

A test checks the schema's nodes, marks and attributes against the format's list. Each fixture in `fixtures.ts` (one per feature, wide characters among them) is put through the schema and written to `editor-documents.json`, with its length. A Rust test in `coldline-model` validates each one, and fails unless the validator accepts it, already in canonical form, with the same length. So when the editor or the validator changes, the two cannot drift apart unnoticed.

**What is sent.** The editor keeps an empty paragraph at the end, so that the caret can always go below a table or code block. The composer drops empty paragraphs at the end before it counts and sends.

### Links

- **Adding one.** The link button, or ⇧⌘U, opens a row above the text with the address, Apply, Cancel and, on a link, Remove. ⌘K is not used, because it is the Ask box's (decision 0044).
- **Checks.** The address is checked by the validator's rule (`linkAllowed`): `https://`, `http://`, `mailto:` or `coldline:` and an id. Anything else, `javascript:` among them, is refused, and the row says what a link may be.
- **Typing and pasting.** Typed or pasted addresses become links by the same rule.
- **Clicking.** A click in the composer does not follow a link.

### Mentions

Typing "@" asks the caller for people and groups matching what follows, and shows up to eight beside the caret, on the side with more room (above it when the composer sits at the foot of the window), each with a second line such as a title or member count.

- While the list is open, the text box is a combobox for assistive technology: it is expanded, and points to the list and to the highlighted option.
- The arrow keys move through the options. Enter or Tab chooses one, and Escape closes the list.
- A chosen mention is one atom, "@" and the label, carrying the principal's id.

### The length

The length is counted as the validator counts it (decision 0027): characters, plus one for each block's end and each mention, image and line break.

- Past 90% of the cap, the row shows "39,100 of 40,000", announced politely.
- Past the cap, it shows how many characters too long in the danger colour, and Send is off.

### A monospace token

Code needs a monospace font, and the tokens had none. `monoFont`, JetBrains Mono as Night shift's headings use, is now a shared token, `--cl-mono-font`, the same in every theme.

### Tests

- **Node tests:** the schema's attributes, links allowed and refused, the length, and dropping trailing empty paragraphs.
- **Rust test:** the fixtures are valid and canonical.
- **Stories**, each also a test in every theme and size class:
  - empty;
  - Enter sending and Shift+Enter breaking a line;
  - Enter continuing a list;
  - ⌘Enter in Mail;
  - Markdown shortcuts for a quote and a code block with its language;
  - the mention list and choosing from it;
  - the formatting bar;
  - the selection bar;
  - a link refused, then accepted;
  - too long;
  - disabled.

  Each sent document is compared with its fixture in canonical form.

## Consequences

- Chat (step 13) and Mail (step 16) use `Composer`. Each gives its placeholder, its send key, its mentions from the directory, and its Attach action, which uploads a file and inserts it with the composer's `insertImage`.
- Drafts across devices (step 13) use `onChange` and `initialContent`.
- Documents (Phase 2) use the same `richTextExtensions()` with collaboration, so a format added to Coldline Rich Text is added once, to the validator, the schema and the fixtures.
