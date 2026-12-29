# 0123: The iPhone Duo, and the shell before enrolment

- **Date:** 2026-11-25
- **Status:** Aaron decided the panes and the order. Claude measured the device and chose the widths, as delegated. The mockups are drawn for Aaron's approval.
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, steps 2, 4 and 5
- **Adds to:** [0120](0120-phase-3-scope.md), [0044](0044-shell-and-org-switcher.md)

## Question

The first build on Aaron's phone ([0121](0121-the-ios-app.md)) signed in, and showed the Mac's screens on a phone. His phone is an iPhone Duo, which folds: a display outside, and a larger one inside. The mockups Aaron approved were drawn for an iPhone and an iPad held upright. What does Coldline show on the Duo, and what is built next?

## Decision

**Aaron, 2026-11-25:**

- **The shell under touch (step 5) is built before enrolling a phone (step 4).** Everything after the shell is tried on the phone, step 4's own screens among them. The steps keep their numbers.
- **On the Duo's inner display: two panes when it is held sideways, one when it is upright.**

**What Claude measured.** The Duo's simulator (Xcode 27.1) reports two built-in displays. The points assume a scale of 3, which step 5 confirms from inside the app, with the safe areas.

| | Pixels | Points |
|---|---|---|
| Outer display, closed | 1398 × 2034 | 466 × 678 |
| Inner display, open and upright | 2007 × 2853 | 669 × 951 |
| Inner display, open and sideways | 2853 × 2007 | 951 × 669 |

Apple's documentation in Xcode says nothing of the Duo by name. Its general advice is what we follow: lay out by the space a window has, and show panes side by side only where there is width for them.

**What follows, chosen by Claude:**

- **The layout follows the window's size, not the device's name.** Narrower than 700 px is the iPhone's layout: one pane at a time, with the bar at the foot. That was 600 px, for an iPad's narrow windows only; 700 keeps the open, upright Duo (669) at one pane and every upright iPad (744 and up) as it was approved. It is also the width from which Chat shows its conversations as a pane.
- **An iPhone at least 700 px wide and 500 px tall has the iPad's layout with two panes and no more.** The app's list is beside what is chosen, and the app's places (mailboxes, an issue list's views, the spaces) are in the column's title, as in any narrow column. In Chat the conversations are beside the one open, and a thread takes the conversation's place. The Mac's three panes would each be too narrow at 951 px.
- **An ordinary iPhone turned sideways keeps the iPhone's layout.** It is wide, and at most 440 px tall, which is what the 500 px is for.
- **The story tests can show a story at a named size:** the iPad on its side (1180 × 820) and in half of that (590 × 820), and the Duo's three. No story is shown in them unless it asks, so the baselines of every other story are as they were.

## Why

- A Duo that opens changes size while the app is running, as an iPad's window does. A layout chosen from the size needs nothing more to follow it.
- 669 px is a comfortable width to read one thing in, and too little for two: a list of 280 px would leave a conversation 389 px, narrower than the closed display shows it.

## What Apple's guidance says

Read on 2026-11-25, after the mockups were drawn: "Preparing your app for iPhone Duo" (developer documentation) and "Designing for iPhone Duo" (Human Interface Guidelines). Xcode's documentation search did not return them; Aaron gave the links.

- **The system moves bars to the side.** On the outer display, and on the inner display in landscape, the toolbar, tab bar and navigation controls stand vertically along the trailing edge, on the same side in right-to-left languages. The inner display upright keeps horizontal bars. Only system bars in system containers get this, and Apple says not to override it.
- **Compact width outside, regular inside.** Apple's Mail shows one pane closed and list beside message open. Aaron's choice above, one pane on the inner display upright, differs from that example and stands.
- **A screen for a task minimises the tab bar** to one control, and keeps its toolbar.
- **The fold and the cameras are reserved regions.** Partly folded, the middle of the inner display is left out; system containers arrange themselves round it, and a custom view asks for the regions (`UIView.ReservedRegion`).
- **The app can be given half the inner display,** beside another app.
- **Layout follows the space the app has,** never the device's kind, its orientation or its screen's size. `layoutFor` already takes the window's size; its use of the platform is to be looked at again in step 5.
- Building with the iOS 27.1 SDK or later is what lets the app fill the display. From April 2027 a submission to the App Store needs screenshots for the Duo.

**What follows.** Aaron wants iOS's own components for navigation at the top level (2026-11-25). With the above, that means a real tab bar and real navigation bars round the web view, which the mockups can only stand in for ([0124](0124-the-iphones-tab-bar.md)). The closed-Duo mockups with a bar along the bottom are not what the system will draw. The spike was run the same day and passed ([0125](0125-ios-chrome-spike.md)): the shell on iOS is the system's tab bar and split view, with a web view for each column. So the two-pane layout the page draws for an iPhone wide and tall enough, added with these mockups, is not what the Duo will show; the size test that chooses one column or two (700 pt wide, 500 pt tall) is kept, and is the one 0125 uses.

## Consequences

- Mail, Issues and Docs have a layout they did not have: two panes. It is used only on an iPhone wide enough. An iPad held upright keeps one pane and its places in the title, as approved.
- The closed Duo is about 200 px shorter than an iPhone. The mockups show what that leaves on each screen; with the keyboard up it leaves less, which step 5 settles on the device.
- Mockups, as stories under Mockups: `Duo closed`, `Duo open` and `Duo sideways`, and `iPad landscape` and `iPad half`, for Chat, Mail, Issues, Docs' files and Home.
- Spec 9.2 and 9.6 say this. The plan's step 5 names the sizes.
