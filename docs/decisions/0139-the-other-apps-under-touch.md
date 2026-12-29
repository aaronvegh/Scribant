# 0139: Mail, Docs, Issues, Home, search and Settings under the touch idiom

- **Date:** 2026-11-29
- **Status:** Approved by Aaron on 2026-11-29 ("Otherwise things look good, proceed"), with one fix: a Docs folder's names sat against their icons. Step 2's mockups are done.
- **Spec sections:** 8.4, 8.11, 9.2, 9.7
- **Plan:** phase-3-plan.md, step 2
- **Builds on:** [0093](0093-phase-2-scope.md), [0127](0127-ios-navigation-stack.md), [0128](0128-ios-split-view.md), [0129](0129-ios-sheets.md), [0130](0130-ios-documents.md), [0131](0131-ios-keyboard-and-sidebar.md), [0132](0132-the-touch-idiom.md), [0135](0135-go-to-in-the-system-search-field.md)

## Question

Decision 0132 drew Chat under the touch idiom first, as the proof. The other apps were to follow. On 2026-11-29 Aaron asked for the plan to be worked in order, from the top, and these mockups are its first open item. Step 2 also asks for the Docs editor with the keyboard up, with its formatting bar docked to the keyboard, and that was not yet drawn.

How do Mail, Docs, Issues, Home, Search and Settings look under touch, and what does each one need from the shell or from the system's bar?

## Decision

Each app is drawn as Chat is. The stories use the real shell inside the stand-in for the system's bars, with the app's real parts in their touch forms. Each app has its own story file under Mockups:

- `IosMail.stories.tsx`
- `IosDocs.stories.tsx`
- `IosIssues.stories.tsx`
- `IosHome.stories.tsx`

Each file shows the iPhone. Mail, Docs and Issues also show the Duo closed, open and sideways, and the iPad upright and on its side. Home shows the Duo closed and the iPad.

### What all the apps share

- **Lists follow Chat's touch form.** They run from edge to edge at the layout margin, with rows of at least 44 pt. A line between rows starts where the words start. These lists are the mailboxes, a mailbox, Docs' places and a folder, and Issues' lists and issues.
- **The search field is a filled capsule in every app.** The capsule rule was Chat's own; it now belongs to the search field itself.
- **Segmented controls have equal segments** under touch, as iOS draws them. Issues' layout choice and Search's order use them.
- **What a screen does goes into the system's bar, not onto the page.**
  - The commonest actions are the bar's items.
  - The rest go in the bar's "…" menu, which the contract already carries (0130).
  - The page keeps only what is changed in place, such as an issue's fields or a ticket's.
- **In iOS's stack, the system's bar carries the title.** The page does not repeat it.

### Mail

- **A conversation:**
  - The page shows no toolbar of its own.
  - Archive and Delete are the bar's items.
  - Reply All, Forward, Star, Mark as Unread, Move, Label and Discuss in Chat are in the "…" menu.
  - Reply is the box at the foot of the conversation.
- **Writing a mail** is a page in the system's sheet (0129), with Cancel and Send in the sheet's bar. Its tools are at the foot of the page, and the compose window's own controls are not shown.
- **A ticket** keeps its fields and notes on the page. Its status, priority and assignee are changed in place.

### Docs

- **The places and a folder** are lists. A folder is drawn as the Files app draws one (0130), its rows at the layout margin with clear room between each icon and its name. The room was meant to be there since 2026-11-27, but React Aria draws a row's cell as `display: contents`, so a gap set on the cell did nothing; it is now the row's own.
- **A file** is shown in the viewer.
- **The editor with the keyboard up:**
  - The page runs from edge to edge below 700 px. Below that width there is no paper page.
  - The text is at the layout margin.
  - The formatting bar is docked at the foot of the page, so it sits just over the keyboard. This is the plan's "formatting bar docked to the keyboard".
- **The document's items** are Close, Share, Comments, Versions and Details. Its "…" menu has Suggest Changes, Rename, Move, Duplicate, Star, Download as PDF and Move to Trash.
- **Comments and Versions** take the page's whole width on an iPhone until they are closed, as 0130 has them. Versions compares a chosen version with now.

### Issues

- **The lists and views** are the first screen.
- **The issues** are iOS's list. Each row shows its key, title, status and assignee. The Mac's table columns are not used.
- **The milestone board** is a list grouped by status. A board's columns do not fit on a phone.
- **An issue:**
  - Its fields stay on the page.
  - Mark Fixed, Assign to Me, Edit and Discuss in Chat move from under the fields into the bar's "…" menu.
  - File is the bar's create item, so the page's File button is not shown in the stack.

The stand-in draws both of the app's columns in one document. A width query therefore measures the whole screen, not the column. So the list pane marks itself when it is stacked (`data-stacked`), and the narrow rules apply to it then.

### Home, search and Settings

- **Home's first screen** is at the layout margin, with the large title at the title size.
- **Search** has two screens in iOS's stack. This is a proposal:
  - The first screen is what is searched for, and where: the Mac's sidebar, with the field, the filters, the saved searches and the recent ones.
  - The results are pushed over it, titled with the words. The bar's back button returns to the search.
  - On a wide screen the two stand side by side, as on the Mac.
  - Today the app gives Search on iOS one screen, the results. That screen has no field, so the person cannot change the search after Go To's Open Search (0135). SearchApp is to give these two levels when Search's touch forms are built (step 13).
- **Settings' Appearance and Notifications** are screens of the system's sheet, as Devices is (0137).
  - Notifications now names the device it mutes. It says "Mute notifications on this iPhone", "… on this iPad" or "… on this Mac". Before, it always named the Mac.
  - That fix is in the app, not only in the mockup.

### For the iOS shell

Decision 0130 put the bar's items into the contract (`SystemItemId`). The mockups need two more items: **Archive** and **Delete** for a mail conversation. The stand-in draws them through its `items` override until the iOS shell's work adds them to the contract.

## Consequences

- These shared parts change under touch, so their iPhone, iPad and Duo screenshots are drawn again:
  - the search field;
  - the segmented control;
  - Mail's lists, reader and compose;
  - Docs' document and editor;
  - Issues' lists;
  - Home;
  - Search.

  The Mac's screenshots do not change.
- The composer's touch pill is now only for the non-document composer. Before, it also caught the document editor's comment box. This fixes the comment box on iOS.
- The old phone mockups stay until each app's touch forms are built from these.
- `MailReader` takes `toolbar`, and `IssueDetail` takes `actions`. Each says whether the part draws its own action buttons. Under the system's bar it does not.
