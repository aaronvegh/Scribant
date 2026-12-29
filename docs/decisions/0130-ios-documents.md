# 0130: On iOS a document's controls are the system bar's, and a level may have items of its own

- **Date:** 2026-11-26
- **Status:** From Aaron's feedback on the iPhone Duo, 2026-11-26. How it is built is decided by Claude, as delegated.
- **Spec sections:** 8.4, 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0093](0093-phase-2-scope.md), [0126](0126-the-ios-shell-plugin.md), [0127](0127-ios-navigation-stack.md), [0128](0128-ios-split-view.md)

## Question

Aaron found Docs on his iPhone Duo "kind of a mess":

- A document opened with no way to close it.
- Its formatting bar wrapped onto a second row on the inner display held sideways.
- Nothing showed what the Mac shows of a document: where it is, who owns it, when it changed, and who has access.
- The controls were too small and did not line up with each other.
- Share opened a view that lay under the sidebar and could not be used.

The cause was one thing. Inside the system's shell (0127) the page drew the Mac's document header with the system's bar above it. The page left out the title and the file menu, since the bar has the title, and with the menu went rename, move, duplicate, star, download and trash. What it kept was a row of the Mac's small toggles beside a full-size Share button. Beside the list, in the detail column of two (0128), the document had no back button, and the page's own Close was one of the parts left out.

## Decision

### A level may have items of its own

Until now the bar's items were the shell's: the app's way to make something new, Ask and the person. Each is described once, over the list (0128). A level of an app may now also have:

- **Items of its own in the bar**, from a short list, each with its symbol in the gate's list (0126). These are Share (`square.and.arrow.up`), Comments (`text.bubble`), Versions (`clock.arrow.circlepath`), Details (`info.circle`) and Close (`xmark`).
- **A "…" menu of its commands**, which the system draws. The contract had room for it from 0126, and nothing had used it.

- **Their symbols** were added for a conversation: who is in it (`person.2`), its star (`star`, or `star.fill` once starred) and its details.

Where each item stands:

- Close stands at the start of the bar. It is shown only in the detail column of two, the one place with no back button to close by. In one column the back button does it, and Close is left out.
- Share is the last of a level's items to give way when room is short, as in Apple's apps.
- Ask and the person are on the first screen of each app only. Deeper in, they took the room of the level's own items and cut the title short: on the iPhone, Share, Comments, Versions, Details and even the title went into the "…" menu, while Ask and the person stayed. In Mail they cut the subject short (Aaron, 2026-11-26).
- The app's way to make something new is on the screens of the list, never on a screen for a task or beside the list.

An item chosen in the detail column's bar goes to the detail column's page, which draws what it acts on. Before, every choice went to the main page. Share chosen there would have opened over the list, not over the document.

### A document's bar

On iOS a document's screen is titled with the document's name and has:

- **In the bar:** Share, Comments, Versions and Details.
- **In its "…" menu:** Suggest Changes (or Edit Directly), Rename, Move, Duplicate, Star (or Remove Star), Download as PDF, Word or Markdown, and Move to Trash.
- **Beside the list:** Close, which closes the document and leaves nothing chosen in the list.

The page keeps, at its end, who else is in the document and how the person is changing it: Editing or Suggesting, or what they may do. On the Mac nothing changes.

### Details

Details shows a screen over the document: the item's details as the Mac shows them beside the list. That means where it is, its owner, when it was made and changed, and who has access, with Share. Going back returns to the document. Docs' location, which keeps the two pages of two columns in one place, now says whether the details are shown.

### The formatting bar is one row

Inside the system's shell the formatting bar does not wrap. Where it is short of room it scrolls sideways, as the formatting bars of Apple's apps do. Its controls are 44 points, Apple's touch target, like every control where the pointer is a finger (spec 9.2).

On a phone there is no room beside the page for the comments or versions panel. It takes the page's width until it is closed by its own Close.

### Sheets keep clear of the system's bars

The page's sheets and dialogs were placed from the top of the web view, which lies under the system's bars. Share's sheet began under the bar, with its title and its field for people hidden. Every modal now keeps clear of the safe areas, which name what stands over the page. On the Mac, and in the stories, they are nought.

### A conversation's bar

The row over a conversation, with who is in it, its star and its details, was the Mac's. Inside the system's shell it was too small to tap, and on the Duo it stayed after the display was turned on its side. Inside the system's shell the page no longer draws it. Who is in it, its star and its details are items of the conversation's bar, beside its title (Aaron, 2026-11-26). A thread over it has none.

### Docs is a list of its own on iOS

In the first round Docs' list level was the Mac's browser: its search, its views, its filters and its table, narrowed. In two columns it was crammed into the sidebar. On iOS, Docs does not follow the Mac's layout (Aaron, 2026-11-26). It is a list, as the Files app draws one:

- **The first screen** has the lists (Recent, Starred, Shared with Me, My Files) and the spaces, each a row that is gone into. The spaces are not a tree there: a space's folders are its own screen's rows.
- **Each folder gone into is a screen of its own** over the one it is in. Going back returns to the folder before, as it was. Docs keeps the places gone into, so a folder reached by a link has its path as its screens.
- **Each row** has the item's icon and name. Under the name it says when the item changed and whose it is; for a file, its size instead of the owner; for a folder, how many items it holds. Who is editing a document, or has a file checked out, is said in their place, as on the Mac.
- **A folder** has a chevron. A document opens as before, and a file opens in the viewer.
- **Each row has a Details button** (`info.circle`). It shows a screen with what the Mac shows beside the list: where the item is, its owner, when it was made and changed, who has access, and, for a file, its versions and check-out. An open file has Share and Details in its bar, as a document does.
- **The folder's "…" menu** has New Folder, Upload and Import, where new things may go. New Document is the app's way to make something new, in the bar.

There is no search in Docs' list on iOS. The system's Search tab searches documents and files as it does everything else (spec 8.6). There are no filters or other views. In the stack the list's title is the bar's.

## Consequences

- Everything the Mac does to an open document can be done on iOS, from the system's bar and its menu.
- The scrim of a sheet drawn by the page still leaves the system's bars lit, as 0125 found. Share is a sheet of the page's, not a sheet of the system's like a mail being written (0129). Making it the system's would need Share to be a page of its own, in a window of its own. That is left until a sheet of the page's is found to do harm.
- The stories show the list as iOS draws it, empty and with items. They check that a tap on a folder goes into it, and that a row's Details does not open the item.
- The UI test opens a new document in My files on each simulator. It checks that the document has Share in the bar, and that the formatting bar is one row. It checks that Share's sheet can be used, that Details shows over the document and goes back to it, and that the document closes: by Close beside the list, and by going back in one column, where it has no Close.
