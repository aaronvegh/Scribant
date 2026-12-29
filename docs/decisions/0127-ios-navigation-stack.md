# 0127: On iOS each app's places, list and item are the system's navigation stack

- **Date:** 2026-11-25
- **Status:** The design is Aaron's, from his notes on the first build of 0126 on his iPhone Duo, 2026-11-25. How it is built is decided by Claude, as delegated.
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0120](0120-phase-3-scope.md), [0125](0125-ios-chrome-spike.md), [0126](0126-the-ios-shell-plugin.md)
- **Replaces:** in 0125, "a third level lives inside the detail page" (Aaron's "go cheaper"); in 0126, the bar's *Places* item and the panel it opened

## Question

Aaron used the first build of 0126 on his Duo. His notes:

1. A tall band across the top of every screen takes too much room.
2. Opening a mail message put an oversized view over the list, which then could not be closed.
3. "All apps should allow swiping back to leave nested views": from a conversation to the channels, from a mailbox to the mailboxes, and from a message or a thread to its list.
4. Docs was wider than the iPhone and had to be panned sideways, and an open document had no way back to the list. "This convention of showing the top-level list in Mail, Chat, Docs and maybe Issues, as a popover, is gross and I hate it. Let's treat it like a navigation stack on iOS instead."

"Overall, we just want to look like a well-behaved native platform citizen here."

How does each app become a navigation stack of the system's, with the one web view of 0126?

## Decision

### Every app is three levels deep, and each level is a screen of the system's

The apps already have the same shape. 0120 drew it for the iPhone mockups:

| App | Places | List | Item |
|---|---|---|---|
| Chat | Its channels and conversations | The conversation | A thread |
| Mail | Its mailboxes | A mailbox | A conversation |
| Docs | Its spaces and folders | A folder | A document or a file |
| Issues | Its lists and views | A list | An issue |

- **The app describes its levels, and the system pushes a screen for each** in the tab's `UINavigationController`. The system's back button and the edge swipe pop it, as in any iOS app. Each screen's navigation bar has that level's title, and the back button is named after the level below.
- **The levels are used at every width,** until the split view of 0125 comes, the next part, which will show a list beside what is open where the size class is regular. As first built, an app wide enough to show its places as a pane kept its own panes, judged by the column's width. On Aaron's Duo held sideways (951 pt) that width was on the line: opening a message hid the tab bar, which widened the column past it, so the page left the stack mid-push and drew Mail's old reader over the list, and the system popped and the tab bar returned (Aaron's pictures, 2026-11-25). Nothing the stack changes may decide whether there is a stack.
- **Where an app opens** follows Apple's own apps. Mail opens on its inbox, with the mailboxes one back. Chat, Docs and Issues open on their places.
- **The *Places* item and the panel it opened are gone.**
- **The tab bar stays in place on every screen,** as Aaron answered in 0125 ("for now"), which replaced 0124's choice that it gives way on a pushed screen. A screen to do something in (a conversation, a thread, a message, a document, a file, an issue) is marked as a task, the contract's flag of 0126: where the bars stand down the side, as on the Duo, it lets the system minimise the tab bar when room is short (`verticalBarCompressionBehavior`), as Apple's guidance has it. As first built the tab bar was hidden on such a screen, from 0124; Aaron saw it come and go (2026-11-26), and it was taken out.
- **A tap is a tap.** In the stack, choosing a row pushes a screen, so a finger that moves more than a tap allows (10 px) is scrolling or swiping, and what it began on is not pressed: the shell turns its lifting into a cancel before the page's lists see it. A swipe right anywhere on the content is iOS 26's way back, and is the system's. Mail's rows are dragged onto a mailbox by a mouse or a trackpad only; a finger that moved on a row had chosen it, which opened it. Aaron found swipes in Mail taken for taps (2026-11-26).

### One web view, and a picture of the screen left behind

There is one web view, as in 0126. It moves to the screen in front.

1. **Before the page shows another level, it asks the system to cover it** (`cover`). The system lays a snapshot of the web view over it (`snapshotView(afterScreenUpdates: false)`) and answers.
2. **The page then shows the new level.** Once it is drawn, the page tells the system the levels (`set_stack`).
3. **The system then pushes or pops.** It moves the web view to the screen in front, and the snapshot stays on the screen left behind. Swiping back shows that snapshot at once, and the edge swipe follows the finger.
4. **When the person pops a screen,** by the back button or the swipe, the system moves the web view under the snapshot of the screen now in front, and tells the page (`back`). The page shows that level, sends the levels again, and the system takes the snapshot away.

Hotwire Native uses the same technique to move one web view between native screens. The alternative, a web view per screen, costs about 95 MB each (0125) and a second copy of the app per level.

- **A cover the page never follows up is taken away after a second,** so a fault in the page cannot freeze the screen.
- **When the screen's size changes, the snapshots of the screens behind are dropped,** since they no longer fit. Those screens show their background until the page draws them.

### The page keeps every level of the stack mounted

The page draws each level the stack holds, one over another, and only the one in front can be seen. Going back shows the list where it was left: its scroll position, and what was chosen in it. This is what a native list does.

### Their own back buttons go

Where an app drew a way back of its own for a narrow column, the stack's levels leave it out. The system's back button and swipe are the way back.

## Not in this part

- **The split view and a second web view** (0125). Until then the Duo opened and the iPad show each app as a stack, one screen at a time.
- **Folders within folders in Docs as levels of their own,** as in Apple's Files. The model has room for more levels than three; Docs is the app that will use them.
- **The system's sheets for the page's sheets, and the app's own buttons as the bar's.**

## Consequences

- The contract changes: `set_bar` becomes `set_stack`, a tab's levels each with its bar; `cover` is new; the system tells the page `back`. The gate, the Swift model, the examples and the bridge change together.
- `AppView` gains its levels, and each app's hook describes them.
- `scripts/ios-test.sh` swipes back from each level it pushes, and has the Owner mail Sam so that the test opens a message upright and on its side.
