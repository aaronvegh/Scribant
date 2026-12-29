# 0141: The iOS shell without flashes, and a slow swipe back that chooses nothing

- **Date:** 2026-11-29
- **Status:** Decided. Aaron chose how an app is first switched to. Claude decided the rest, as delegated.
- **Spec sections:** 9.2
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0126](0126-the-ios-shell-plugin.md), [0127](0127-ios-navigation-stack.md), [0128](0128-ios-split-view.md), [0131](0131-ios-keyboard-and-sidebar.md), [0133](0133-ios-context-menus.md)

## Question

On 2026-11-29 Aaron sent a screen recording from his iPhone Duo, open and on its side. It showed four faults.

1. **The first switch to an app.** For a frame, the app's list filled the whole screen, with no panel and no bar, and then it jumped into its panel. This happened in every app, on every device, the first time it was chosen.
2. **Going deeper in the list.** For a frame, the list being left and the list being opened showed on top of each other.
3. **The first swipe back to a screen.** An app can open on a deeper screen: Mail opens on its inbox. The screen under it had never been shown. A swipe back slid it in empty, and the list was drawn into it only once the finger was lifted.
4. **A slow swipe back on a row chose that row.** This happened both when the swipe went back and when it was called off. In Mail it also opened the mail. The simulator test showed the same with a drag at a thumb's pace, 300 points a second. A quicker flick went back cleanly. On CI's slower Mac, even the quick flick failed.

## Decision

### The first switch to an app waits until the app is drawn

Aaron chose this: "B is fine". The other choice was to switch at once and show the new tab empty until it was drawn.

- A tab that has never been in front is not selected when it is tapped.
  - A picture of the screen in front is laid over it.
  - The page is told the tab was chosen, and draws that app under the picture.
- When the page says it has drawn the app's stack, the shell does three things:
  - it lays out the tab's columns;
  - it puts the tab in front;
  - it keeps the page out of sight until the page has drawn again at the new column's size.

  The page then shows. The tap answers about a tenth of a second later, and nothing flashes.
- A tab already seen switches at once, as before. Its screens have pictures.
- If the page does not draw the app within a second, the tab is selected anyway.

### A picture over the list column is on solid ground

In the list column of two, the page is see-through, so the panel's colour shows through it. A picture of it was see-through too. Laid over the page while the page drew the next level, it showed both lists. The picture now stands on the screen's own colour.

### A swipe back to a screen with no picture peeks

The shell tells the page **`peek`**, an event added to the contract (0126), with the depth of the level the swipe is bringing in.

- **The page shows that level, without going back.** Every level is kept drawn (0127), so the page only changes which one is in front. The page is moved to the screen sliding in and shows once it has drawn.
- **Let go of, the swipe goes back as before, with `back`.** The page already shows that level.
- **Called off, `peek` comes with no depth.** The page shows what it did before, back in the screen it never left. That screen keeps its picture until the page has drawn it again.
- **This applies to the one column and the list column.** The detail column's page is a page of its own, and is not told of peeks.

Rust reads the event and Swift writes it, and both check it against `ios/Contract/events.json`.

### The page calls a touch off when a swipe of the system's begins

- **The cause.** A touch that began on a row reaches the page. Once the system's swipe back takes the touch, WebKit tells the page that the touch was called off, but only some time later. A slow swipe held the row long enough to be a long press, and React Aria's long press chose the row.
- **The fix.** When a swipe back begins, the shell sends each page an event, `coldline:system-gesture`, as the Settings sheet already sends its page `coldline:close`.
  - The page's guard calls the touch off on the spot (`useTapsOnly` in `Shell.tsx`), so no press or long press is left running.
  - That guard stops a moving touch being taken for a tap (Aaron, 2026-11-26).
- **A second fix to the same guard.** It now follows the element it watches. Before, it watched the element of the first app shown, even after another app's took its place.

## Consequences

- Choosing a tab for the first time answers a little later. Once each tab has been seen, choosing it is as quick as before.
- The simulator test now swipes back from a mail at 300 points a second. That is a thumb's pace, not XCTest's flick, and it passes.
- The contract has one more event, `peek`.
- Spec 9.2 says this.

## Amended by 0146 (2026-12-01)

Aaron chose that a swipe right on a mail's row is the row's, as in Apple's Mail: it marks the mail read or unread, and no longer goes back. The swipe from the screen's edge still goes back from over a row. The simulator test now goes back that way. See [0146](0146-mail-on-ios.md).
