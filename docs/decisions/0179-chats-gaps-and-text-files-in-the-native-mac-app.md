# 0179: Chat's gaps and text files in the native Mac app

- **Date:** 2026-12-14
- **Status:** Decided by Aaron, on the mocks in `spikes/6-native-mac` and two questions.
- **Spec sections:** 8.2, 8.4
- **Builds on:** [0174](0174-the-mac-app-goes-native.md), [0115](0115-text-files-in-the-editor-and-upload-progress.md)

## Question

The native Chat could read and post, and nothing more. What do starting a conversation, files and mentions while writing, changing a message and search look like on the Mac? And how is a text or Markdown file changed in Docs, now that a document has a window of its own?

## Decision

- **Search in Chat is Chat's own.** The toolbar's search field finds messages, in all of Chat or in the open conversation; what it finds takes the conversation's place, grouped by conversation, and choosing a message goes to it. A search across every app is a window of its own, later.
- **A Markdown file is shown as what it says,** with the bar of what can be done to its words, as a document is. A text file is shown as it is, in a face of one width. Neither has Suggesting, comments or a panel of versions: a file's versions are in Docs' browser.
- Aaron also approved, as mocked:
  - **New Conversation** at the top of Chat's sidebar, as a sheet in which people are added as to a new mail message. People the user already has a conversation with open that one.
  - **A paperclip in the composer,** with the files attached as chips above the words, each with how far it has uploaded.
  - **The people an "@" could mean,** in the system's list by the words.
  - **One's own message changed where it stands:** Return keeps it and Escape leaves it. Edit and Delete are in the message's menu, and Delete asks first.

## Why

Search in the toolbar is where a Mac app's search is. A Markdown file's marks are for programs; a person reads what they say.

## Consequences

- `scribant-bridge` gains Chat's requests for changing and deleting a message, starting a direct conversation and search.
- Going to a message shows its conversation back to it. A message the Mac does not hold is fetched first when the user may see it.
