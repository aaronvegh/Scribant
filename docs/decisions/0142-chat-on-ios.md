# 0142: Chat on iOS: attaching from Photos and the camera, small titles, and opening attachments

- **Date:** 2026-11-29
- **Status:** Decided. Aaron chose how attaching is offered, the titles and where attachments open. Claude decided the rest, as delegated.
- **Spec sections:** 9.2, 5.11
- **Plan:** phase-3-plan.md, step 9
- **Builds on:** [0076](0076-attachments.md), [0126](0126-the-ios-shell-plugin.md), [0127](0127-ios-navigation-stack.md), [0132](0132-the-touch-idiom.md), [0133](0133-ios-context-menus.md)

## Question

Step 9 builds Chat on iOS: the list, a conversation and a thread as screens pushed one over another, writing with the keyboard up, attaching from Photos, the camera and Files, reacting, and every action of a message under a long press. Step 5 had already built most of it. Three things were open:

1. How a person attaches from the photo library and the camera. The composer's "+" held only Attach files, which opened Files.
2. Whether each app's first screen has an iOS large title, as the approved mockup draws it. The app used small titles everywhere.
3. What tapping an attachment does on iOS. On the Mac it opens in its own app. On iOS it was refused.

## Decision

### The "+" attaches from the photo library, the camera and Files

Aaron chose this (2026-11-29). The other choice was a row of icons above the composer, as Apple Mail's format bar has.

- The composer's "+" holds **Photo Library**, **Take Photo** and **Choose File**, then a line, then the ways to send later. This is the order iOS's own menus use.
- **Photo Library** shows the system's photo picker (`PHPickerViewController`), for photos and videos. It asks for no permission: the picker runs outside the app and gives only what is chosen. The person may choose as many as the message has room for, at most 20.
- **Take Photo** shows the system's camera (`UIImagePickerController`). The camera is asked for only now, as the person chooses to take a photo. The photo is a JPEG named "Photo", in the person's language.
- **Choose File** shows Files, as Attach did before.

**How the photo reaches the core.** The web view never names a path (0076). The shell's two new commands, `pick_photos` and `take_photo`, pass the gate as every other command does (0126).

- The shell writes each photo or video into a folder of its own, named by a random id, in the app's temporary folder's `Coldline Picked`.
- The shell gives the page only the ids and names.
- The page asks the core to attach them by id (`attach_picked`). Rust takes an id only as a UUID, which names one folder holding one file. It seals the file into the cache, as it does a file from the Open panel, and removes the plain copy.
- The folder is emptied when the app starts, in case a photo was chosen and never attached.

Either column's page may ask, because in two columns a conversation's composer is in the detail column's page.

Tauri's dialog plugin can show the photo picker too, but it was not used. It writes plain copies into the app's caches and leaves them there. It also gathers the chosen files from several threads at once, without a lock.

### Every screen keeps a small title

Aaron first chose large titles for each app's first screen, which shrink into the bar as the list scrolls, as in Messages, Mail and Files (2026-11-29). He then dropped them, the same day.

The reason is how our lists scroll. A list scrolls inside the page, where UIKit cannot follow it. Two ways would let the title follow the finger:

- rework how every app's first screen scrolls;
- mirror the page's scrolling into a hidden scroll view of UIKit's.

Each is a day or more of work, with some risk. A large title that only snaps into the bar once the list moves was offered too.

Every screen keeps a small title, as before. The mockups, which drew the first screens with large titles, now draw them small.

### An attachment opens in Docs' viewer

Aaron chose this (2026-11-29). On iOS, a tapped attachment opens in Docs' own file viewer, which step 11 builds. Until then it is refused, as now. The other choice was the system's Quick Look.

### The mockup

The Chat mockup (`Mockups/iOS Chat`) gains a thread, at every size, and the "+"'s new items. A long press now shows a stand-in for the system's context menu, which replaces the page's own sheet (0133). Aaron approved these additions on 2026-11-29.

## Consequences

- The shell's contract has two more commands, `pick_photos` and `take_photo`, and one more answer, `ShellPicked`. Their examples are in `ios/Contract`.
- The camera's usage description also names photos.
- The simulator test replies in a thread with a photo from the library. The script adds the photo to the simulator's library first. The camera is seen on a device, because the simulator has none.
- Opening an attachment on iOS comes with step 11.
- Spec 9.2 says this.
