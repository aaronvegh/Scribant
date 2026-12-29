# 0178: Docs in the native Mac app

- **Date:** 2026-12-13
- **Status:** Decided by Aaron, on the mocks in `spikes/6-native-mac` and three questions.
- **Spec sections:** 8.4
- **Changes:** [0094](0094-docs-as-a-file-repository.md) (the navigator beside an open document), [0112](0112-docs-in-the-mac-app.md) (the file viewer)

## Question

Decision 0174 gives each document a window of its own, with the editor in a web view. Decision 0094 kept Docs' navigator beside an open document, and the app before the native one drew the editor's bar, its comments and its versions in the page. What of that carries over?

## Decision

- **A document's window has no navigator.** Docs' window is the navigator; a document's More menu shows it in its folder.
- **Only the page is the web.** The window's toolbar, the bar of what can be done to the words, and the panel of comments and versions are the Mac's own. The page tells the window what is selected, what formatting is in force and the order of its comments, and the window tells the page what to do.
- **Files are looked at with Quick Look**, in place of the earlier app's viewer. Open in its app stays, with the offer to upload a saved copy as the file's next version.
- Aaron also approved, as mocked: the browser as icons, a list or columns, with what is known of the chosen item beside it; the formatting bar under the title bar, as in a new message's window; the document's title at the top of its page, with its owner and when it was changed; and comments as a panel of cards in the order of the words they are about.

## Why

A Mac app's chrome should be the Mac's. Quick Look shows what the Mac can show, with no preview made by the server.

## Consequences

- The web editor gets an entry of its own, loaded in the window's web view, and the bridge carries a document's session: its state, each update, and what the page and the window say to each other.
- The server's PDF previews of Office files are not used by the Mac app.
