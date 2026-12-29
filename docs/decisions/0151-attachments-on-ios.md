# 0151: Attachments on iOS open in Docs' viewer

- **Date:** 2026-12-02
- **Status:** Decided. Aaron chose Docs' viewer for attachments on iOS (2026-11-29, [0142](0142-chat-on-ios.md)). Claude chose how to build it, which Aaron delegates.
- **Spec sections:** 9.2
- **Plan:** phase-3-plan.md, step 11
- **Builds on:** [0076](0076-attachments.md), [0127](0127-ios-navigation-stack.md), [0128](0128-ios-split-view.md), [0142](0142-chat-on-ios.md), [0150](0150-docs-files-on-ios.md)

## Question

On the Mac an attachment opens in its own app, from a plain copy. iOS has no such call, so since 0142 a tapped attachment on iOS was refused, until step 11 built Docs' viewer. Aaron chose that viewer over the system's Quick Look, which would need a plain copy on disk. Now the viewer and the share sheet are there (0150), how does an attachment reach them, and what are Open and Save on iOS?

## Decision

### A screen pushed over what it is in

On iOS a tapped attachment, in Chat, Mail or Issues, opens in Docs' viewer as a screen pushed over the conversation, mail or issue, with the system's Back. The viewer shows it from the encrypted cache, as it shows a Docs file. The bar's title is the file's name.

- **An image too.** On the Mac an image opens larger in a sheet over the page. On iOS it opens in the viewer, as every file does, and as Photos and Messages push a photo.
- **Two columns.** Which file is shown is part of the app's location, so that in two columns both pages show it (0128). It is pushed in the detail column, where the conversation is.
- **When it goes.** It goes when the person goes back, or anywhere else in the app.
- **One place for it.** The viewer is added by the app around Chat, Mail and Issues, not by each, so every app with attachments shows them the same way.

### Open and Save

- **Open.** The viewer's Open shows the system's share sheet with a plain copy, as Docs' Open in does on iOS (0150). From there the file opens in another app.
- **Save.** An attachment's Save also shows the share sheet, whose Save to Files saves a copy where the person chooses.
- **Docs.** For the same reason, Docs' viewer has no Download on iOS.

iOS's save dialog cannot do this. It saves an empty file where the person chooses and returns that place, which another app's folder does not let Coldline write to.

### From Search

A search result that is a file attached to a message or a mail opens what it is attached to. Search is one screen, with nothing to push the viewer over. In the message or mail the file is one tap away.

## Why

- **Aaron's choice holds.** He chose Docs' viewer in 0142. It keeps the file in the encrypted cache, which the spec asks of every file on a device (5.11).
- **iOS's own way.** A photo or a file opened from a conversation is a screen pushed over it in Messages and Mail, and the Back button returns to the conversation.
- **One share sheet.** On iOS the share sheet is where a file goes to another app or into Files. Two buttons that both show it would be one too many.

## Consequences

- `useViewing` in the app adds the viewer's level to Chat's, Mail's and Issues' levels. The tests check that the file is shown over where it was opened, and kept in the location. They also check that going back closes it, and that the other page shows it once its app is there.
- `FileViewer` may have no Download and no Share. It shows any file by `ViewedFile`, the part of a Docs item it reads.
- The stories `Mockups/iOS Chat/Opening An Attachment`, `Attachment In The Viewer` and `Duo Sideways Attachment` show the viewer pushed over a conversation, in one column and in two.
