# 0027: Coldline Rich Text, and references only to what the writer can see

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.4, 4.5, 4.14, 5.13, 8.1

## Question

Phase 1 step 2 brings the `rich_text` field kind, which Phase 0 refused until Spike 3 chose the editor (decision 0007). Spike 3 chose Tiptap (decision 0013). Three details were open:

- how the server validates a document: by Tiptap's schema written again in Rust, or by one schema description that both the editor's schema and the Rust validator are generated from (the plan's decisions table);
- which nodes, marks and attributes Coldline Rich Text allows;
- how mentions, links to objects and inline images are checked.

Writing this step also showed a gap from Phase 0. The store checked only that a referenced object existed. Someone writing a `ref` or `file` field could therefore probe ids they cannot see, and the error even named the hidden object's type. That breaks spec 4.14 (ids reveal nothing) and spec 4.5 (linking needs `view` on the target).

## Decision

**Validation is written in Rust, node by node.** `coldline_model::rich_text` is the one definition of the format. The server checks every rich-text field with it, and the client core uses it before sending. The editor's Tiptap schema in the client (step 12) is tested against it: every document the editor can produce must pass, and its tests use the same examples.

**The format** is Tiptap's JSON, with only these nodes:

| Node | Attributes | Content |
| --- | --- | --- |
| `doc` | none | one or more blocks |
| `paragraph` | none | inline content |
| `heading` | `level`: 1 to 3, default 1 | inline content |
| `blockquote` | none | one or more blocks |
| `bulletList` | none | one or more `listItem` |
| `orderedList` | `start`: 1 to a billion, default 1 | one or more `listItem` |
| `listItem` | none | a `paragraph`, then any blocks |
| `codeBlock` | `language`: up to 40 letters, digits and `+#-_.`, or null | plain text, without marks |
| `horizontalRule` | none | nothing |
| `table` | none | one or more `tableRow` |
| `tableRow` | none | one or more `tableCell` or `tableHeader` |
| `tableCell`, `tableHeader` | `colspan`, `rowspan`: 1 to 50, default 1 | one or more blocks |
| `text` | `text` (not empty), `marks` | inline |
| `hardBreak` | none | inline, nothing inside |
| `mention` | `kind`, `id`, `label` | inline, nothing inside |
| `image` | `file`, `alt` | inline, nothing inside |

- **Marks** on text are `bold`, `italic`, `underline`, `strike`, `code` and `link`. Each appears at most once on a text, and `code` goes with no other mark, as in Tiptap.
- **Links** go to `https://`, `http://` or `mailto:` addresses, of up to 2,000 characters without spaces, or to a Coldline object as `coldline:<id>`. Everything else is refused, including `javascript:` and `data:`.
- **Mentions** have a `kind` of `user` or `group` with that principal's `id`, or `here` or `channel`, which have no id. The `label` is the name as written (1 to 1,000 characters); clients show the current name.
- **Images** show a file object by its id, with optional `alt` text. An image never points at a web address, so a message cannot make a reader's client fetch from anywhere outside Coldline.
- **Unknown nodes, marks, attributes and keys are refused**, not dropped, so a client bug shows at once.
- **Limits.** The 40,000-character cap of spec 8.1 counts text characters, plus one for each block's end and each mention, image and hard break; a field may set a lower `max`. Nodes nest at most 32 deep, and a document holds at most 20,000 nodes. Bodies are already at most 1 MiB (spec 4.4).
- **Canonical form.** An accepted document is stored with defaults written out and ids in one form. Marks stay in the order written, which is Tiptap's order. Checking a canonical document again gives the same document.
- **References.** Each mention of a user or group is a principal reference. Each `coldline:` link is an object reference to any type. Each image is a file reference. The validator also returns the document's mentions, once each and including `here` and `channel`, for notifications (step 8), and its plain text, for search (step 9).
- A rich-text field can be `searchable`, but not a column.

**References need `view`.** Every object or file reference in a body must point at something in the org that the writer can see. One the writer cannot see is refused with exactly the error for an id that does not exist, `no object <id> in this org`, which names no type. A reference of the wrong type is named only when the writer can see its target. On an edit, references already in the body before need only still exist: someone who has lost sight of a linked object can still edit the rest of the body.

## Why

- **One generated schema** would need a description language and two generators to keep one small table in step. Tiptap's schema is code (extensions with options), not data, so generating it would mean writing extensions by machine. A hand-written Rust validator is short, and the test that the editor's output passes it catches any drift. The server must check every document anyway, since clients are not trusted to send valid ones (spec 2).
- **Refusing rather than dropping unknown content** keeps what a user sees the same as what is stored.
- **Images only from file objects** keep the closed perimeter (spec 2): reading a message never reveals a reader's address to an outside server.
- **Checking `view` on references** applies spec 4.5's rule for links to every reference, and the same answer for hidden and missing ids is the rule of decision 0008. Not checking again references that were already there avoids a body becoming impossible to edit because someone else changed a grant.

## Consequences

- **Tests:**
  - `crates/coldline-model/src/rich_text.rs` has an example test for every rule above, and property tests: every generated well-formed document is accepted and canonical, and any JSON is refused cleanly or accepted in canonical form;
  - `crates/coldline-store/tests/references.rs` (real PostgreSQL) shows hidden and missing objects refused alike in `ref` fields, links and images, a visible object of the wrong type named, mentions checked, and a kept reference surviving loss of `view`;
  - the existing tests of `ref` fields still pass.
- **Fuzzing:** a new `rich_text` fuzz target, and a rich-text field in the `body` target, run by `scripts/fuzz.sh` in CI.
- **Spec 4.4** no longer refuses rich text; `collaborative` types stay refused until `coldline-docs` in Phase 2. Documents will add the `comment` mark of decision 0013 then.
- **Spec 4.5** states that references in bodies follow the linking rule.
- **Step 12's editor** must enable exactly these Tiptap extensions, and its tests check its output with the client core's validator.
- **Files** (step 6) register `coldline.files.file`; until then no image or `file` reference can pass.
