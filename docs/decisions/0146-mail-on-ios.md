# 0146: Mail on iOS: the bar's actions and swipes on a row

- **Date:** 2026-12-01
- **Status:** Decided. The mockups were approved by Aaron on 2026-11-29 (decision 0139). On 2026-12-01 Aaron chose that a swipe right on a mail's row is the row's, as in Apple's Mail, and not the system's swipe back. Claude chose how to build the rest, which Aaron delegates.
- **Spec sections:** 8.3, 9.2
- **Plan:** phase-3-plan.md, step 10
- **Builds on:** [0080](0080-mail-trash-and-acting-on-the-list.md), [0126](0126-the-ios-shell-plugin.md), [0127](0127-ios-navigation-stack.md), [0129](0129-ios-sheets.md), [0130](0130-ios-documents.md), [0133](0133-ios-context-menus.md), [0139](0139-the-other-apps-under-touch.md), [0141](0141-ios-shell-without-flashes.md)

## Question

Step 10 of the plan brings Mail to iOS: the mailboxes, a mailbox and a conversation as screens of the system's stack, writing in a sheet, swipes on a row as in Apple's Mail, and tickets, notes, outside mail and quarantine as on the Mac.

Most of it was already there. The stack came with 0127, the sheet that keeps its draft with 0129, the long press's menu on a row with 0133, and the touch forms of the lists, a ticket and a note with 0139. Two things were missing:

1. **An open conversation's actions.** The Mac's toolbar was drawn in the page, over the conversation. The mockup put Archive and Delete in the system's bar as items, and the rest in the bar's "…" menu. The shell's contract could not carry either: it had no items for mail, and its menu had no submenus, which Move To and Labels need.
2. **Swipes on a row.** There were none.

## Decision

### The conversation's bar

On iOS the page no longer draws the Mac's toolbar over a conversation. The system's bar has the same actions:

- **Items:** Archive, or Move to Inbox once the conversation is filed. Then Delete, which becomes Delete Permanently in the Trash and asks first, as on the Mac. A conversation found in search is not in a mailbox, so it has neither item.
- **The "…" menu:** Reply All, Forward, Star or Unstar, Mark as Unread, Move To with the mailbox's folders (the current folder dimmed), Labels with Add or Remove for each label, and Discuss in Chat.
- **Reply** is the box at the foot of the conversation. Mail that only machines sent has no box, so Reply heads the menu there, as the Mac's toolbar always has it.

The contract (0126) grows to carry this:

- `archive`, `inbox` and `delete` join the system's items, drawn with the SF Symbols `archivebox`, `tray` and `trash`.
- An entry of the "…" menu may hold one level of entries, drawn by UIKit as a submenu. Nesting further is refused.
- The menu holds as many entries as a context menu, 40, counting each submenu's entries.

The gate in Rust checks all of it, and the examples that both the Rust and the Swift tests read cover a submenu, a menu too long once a submenu is counted, a submenu within a submenu and an id used twice.

### Swipes

Under touch, a finger drawn across a mailbox's row slides the row and shows its actions behind it, in Apple's Mail's order and colours:

- **From the leading edge:** Read or Unread.
- **From the trailing edge:** Archive, Delete and Star, with Archive at the screen's edge. In the Archive and the Trash, Move to Inbox takes Archive's place. The Trash has no Star.

How far the finger goes decides what happens:

- **Part of the way:** the row stays open on its buttons, and a tap on one runs it.
- **Past the buttons and most of the way across, or a flick:** the action at the edge runs at once. A row that leaves the list slides away first.
- **Deleting from the Trash** asks first, as everywhere else. The row slides back while it asks.
- **A touch anywhere else** closes an open row. On the list's rows it does nothing more, as in Apple's Mail.

The colours are tokens: the shared glyph colours for Read (blue), Star (orange), Archive (violet) and Move to Inbox (teal), and the theme's danger pair the other way round for Delete, so it is solid red and its contrast is already checked.

A swipe shares the touch with what else the page and the system do with it:

- **Scrolling.** The browser keeps scrolling the list up and down (`touch-action: pan-y`). A scroll that begins calls the swipe off.
- **The row's own press.** The swipe takes the touch only once it has moved further across than a tap allows, and more across than down. It then calls off the row's press, so nothing opens. A touch that moves never becomes iOS's long press, so the context menu does not show.
- **The system's swipes.** A swipe of the system's, such as going back from the screen's edge, calls the swipe off (0141), and the row slides back.
- **iOS 26's swipe back from anywhere.** A swipe toward the trailing side anywhere on a screen goes back in iOS 26, and it would take Read's swipe before the page could. Since 0141 a swipe right on a mail's row went back to the mailboxes. Aaron chose that the row has it, as in Apple's Mail: a swipe right on a row is Read or Unread, and the person goes back by the swipe from the screen's edge, the back button, or a swipe right on anything that is not a row.

So the shell's contract gains one more command, `hold_swipe`, the main page's alone. As a touch comes down on a row that swipes, the page says so; as one comes down anywhere else, it says it is not. The shell has a gesture on the main web view that only stands in the way: it begins only while the page has said the touch is on such a row, and each stack's swipe back from the middle waits for it to fail. So that swipe back waits for the row, and the edge's swipe back, the stack's other gesture, does not. The gesture never cancels the page's touches. The page speaks as the touch comes down, as it gives the long press's menu (0133), and the system's swipe back only begins once the finger has moved, so the page's word is there first.

Only a touch swipes. A mouse or a trackpad still drags rows onto the mailbox's lists, as on the Mac. The same actions are in the row's long-press menu, which is also where VoiceOver finds them.

### What comes next after an action

On the Mac, after Archive, Move or Delete, the next row is chosen (0080). A row acted on from a long press or a swipe need not be the chosen one. In iOS's stack, choosing a row opens it, so a long press's Archive opened the next conversation. The next row is now chosen only when the row that goes away was chosen.

## Why

- **The system's bar, not the page's toolbar,** as Docs' document has it (0130), and as the approved mockup draws it. Archive and Delete are the actions a person takes most on a conversation, so they are items; the rest fit in the menu.
- **Submenus in the contract, not flattened entries.** Move To with a dozen folders as top-level entries would bury Discuss in Chat. A context menu already allows one level of submenu (0133), so the bar's menu keeps to the same limit.
- **Swipes drawn by the page, not by UIKit.** The rows are the page's, in one web view, so UIKit's swipe actions cannot reach them. The page follows the finger itself, and keeps to Apple's order, colours and thresholds so it feels the same.
- **The row before the swipe back from anywhere,** as Aaron chose. The plan asks for swipes "as in Apple's Mail", and there the row has it. A gesture that the swipe back waits for, rather than one that cancels it, leaves every other gesture of the system's as it was.
- **Choosing the next row only when the chosen one goes.** That is what the rule was for on the Mac. Without it, a long press or a swipe in the stack opened a conversation the person never asked for.

## Consequences

- The stories `Mail/List/Swiping A Row`, `Full Swipes` and `Swiping In The Trash` swipe with a finger's pointer events in WebKit, and check what runs, what asks and that nothing opens. The first keeps a picture of a row open on its buttons.
- The bar's entries are tested in `apps/client/src/mail/bar.test.ts`. The contract's examples, `hold_swipe`'s among them, are read by the Rust tests (`shell/tests.rs`) and the Swift tests.
- The simulator test (`scripts/ios-test.sh`) swipes a mail's row left and opens it on Archive, Delete and Star without leaving the inbox, swipes it right to mark it read and unread again, and goes back by the swipe from the edge. Until now it checked that a swipe right on a mail went back.
- Haptics, which Apple's Mail gives as a full swipe passes its threshold, are not given: the page has no way to ask for them. They can come later through the shell, if they are missed.
