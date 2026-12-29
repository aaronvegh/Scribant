# 0150: Docs' files on iOS: icons, uploads and other apps

- **Date:** 2026-12-02
- **Status:** Decided. Aaron asked for Step 11 to go on after the editor trial (2026-12-02). Claude chose how to build it, following the Files app and Chat's "+" (0142), which Aaron delegates.
- **Spec sections:** 9.2
- **Plan:** phase-3-plan.md, step 11
- **Builds on:** [0126](0126-the-ios-shell-plugin.md), [0130](0130-ios-documents.md), [0133](0133-ios-context-menus.md), [0142](0142-chat-on-ios.md), [0146](0146-mail-on-ios.md)

## Question

Step 11 asks for the browser as a list and as icons, a file that opens in the viewer and from there in another app through the share sheet, and uploading from Photos, the camera and Files. Since 0130 the iOS stack showed a folder only as a list. Upload opened Files alone, and "Open in" failed on iOS: a plain copy was handed to the Mac's `open`, which iOS does not have.

## Decision

### Icons or a list

A folder's "…" menu starts with **Icons** and **List**, the one in use ticked, as the Files app's menu has them. The choice is the one the Mac remembers, kept on each device; the Mac's Columns is not offered on iOS, and a device that last showed columns shows a list. In Icons a tap opens, as in the list. Each item has no Details button there, so its long press menu has **Details**, as Files has Get Info.

### Upload

In a folder where the person may add, the "…" menu's **Upload** is a submenu of **Photo Library**, **Take Photo** and **Choose File**, the order of Chat's "+". The photo picker and the camera are the shell's (0142): they write what they give in the app's temporary folder, and the page passes only ids, to the new command `upload_picked`. Choose File is the system's document picker, as before.

Each upload on iOS is a sealed copy. On the Mac an upload reads the person's own file as it is sent, and resumes from it after a restart. What iOS's pickers give is a copy in a temporary folder that the system may empty before the upload is sent. So on iOS the core copies the file into its encrypted cache first, as it does a file to attach (0076), with the new `Account::upload_copy`, and the upload is sent from there. The picker's plain copy is removed once it is queued.

### Another app

On iOS, **Open in** (the viewer's button and the item's menu) shows the system's share sheet with a plain copy of the file. From there it opens in another app, such as Word or Pages, or goes anywhere the sheet sends it. Rust writes the copy in a folder of the app's temporary folder named by a random id. The page gives only that id to the shell's new commands, `share_file` and `detail_share_file`, one for each page. The gate takes the id only as a UUID written as Rust writes it, so it names one folder and nothing else. On the iPad the sheet points at what was pressed. The shell removes the copy when the sheet closes, and Rust clears any left over when the app starts.

What the other app changes does not come back. On the Mac, Coldline watches the copy and offers to upload a saved change as a new version. iOS gives an app that sends a copy away no way to follow it. A changed file comes back by uploading it.

## Why

- **The Files app is the model** for a folder on iOS (0130), and its "…" menu is where iOS people look for how a folder is shown.
- **One order for the same three sources.** Chat's "+" lists Photo Library, Take Photo and Choose File (0142); Docs lists the same three in the same order.
- **Nothing the person chose is lost.** An upload that waits for the network must still have its content when the network comes back, whatever iOS has cleared meanwhile. The cache keeps it sealed, as the spec has every file kept on a device (5.11).
- **The page never names a path.** As with the photo picker, the shell and Rust agree on a folder, and the page holds only an id the gate checks.

## Consequences

- The contract has 24 commands. Its examples show a share from each page, and the gate refusing a path for an id, a rectangle with no area, and a share from the wrong page.
- `Account::upload_copy` is tested against a real server: the upload finishes after its source is deleted.
- Opening a file attached to a message or a mail on iOS is not part of this record.
