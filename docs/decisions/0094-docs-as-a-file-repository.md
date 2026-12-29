# 0094: Docs as a file repository, beside its editor

- **Date:** 2026-11-20
- **Status:** Decided by Aaron, reviewing the Phase 2 mockups.
- **Spec sections:** 8.4
- **Plan:** phase-2-plan.md, steps 2 and 14

## Question

The first Docs mockups showed the file browser with one list view, and an open document filling the window. Is that enough for keeping files, and for working on documents?

## Decision

Aaron: no, on both counts.

1. **Docs is a file repository as well as an editor.** It holds files Coldline does not edit, such as images, Word documents, spreadsheets, presentations, PDFs and video, as well as Coldline's own documents. The browser shows a folder as the Finder does, in three views, chosen in its toolbar:
   - **List:** name, date modified, size and kind (the Finder's columns), then owner and access.
   - **Icons:** each item's thumbnail from the preview converter.
   - **Columns:** each folder beside the one it is in, with the chosen item's preview and details at the end.
2. **A file Coldline does not edit opens in the viewer:** its pages or picture from the converter, with Download, Share, and Open in its Mac app. Its versions and who has access sit beside it.
3. **File management stays with the document being edited.** Docs' navigator stays beside an open document, with its folder's documents and files listed in the tree and the open one chosen; a sidebar button hides it to write. The folder path over the title opens each folder. A file menu after the title renames, moves, duplicates, stars, downloads (PDF, Word or Markdown), shows the document in its folder, and moves it to the trash.

## Why

A small team keeps its files where it works. If Docs only edits Coldline's documents, the team's other files live in a separate drive, outside Coldline's permissions, search and audit. Mac users already know the Finder's three views, so the browser follows them (9.2). Moving between documents, and renaming or moving the one open, are part of editing, so they belong beside it.

## Consequences

- Spec 8.4 says how the browser shows files, and what the editor keeps beside it.
- The mockups `Mockups/Docs files` (Folder, Icons, Columns, Viewer, Checked out, Sharing) and `Mockups/Docs editor` (Editing together, Suggesting, Versions, File menu) are approved. Plan step 14 builds from them.
- Step 12's previews must make thumbnails for every kind the Icons view shows, not only pages for the viewer.
