# 0124: The iPhone's tab bar

- **Date:** 2026-11-25
- **Status:** Decided by Aaron: a tab bar of places replaces the bar of open apps on the iPhone, and it gives way on a pushed screen. Claude's parts, as delegated: the assistant as a button of its own, and More from a sixth app. The mockups are drawn for Aaron's approval. **Replaced in part by [0125](0125-ios-chrome-spike.md), the same day:** the tab bar is the system's own, not one the page draws; on an iPhone it stays in place on a pushed screen, where this record has it give way; and the iPad has the system's tab bar and split view, where this record keeps the Mac's bar. What stands: the bar is of places, not of open apps, and the assistant sits apart from the tabs.
- **Spec sections:** 9.6
- **Plan:** phase-3-plan.md, step 5
- **Adds to:** [0123](0123-the-iphone-duo.md), [0044](0044-shell-and-org-switcher.md)

## Question

On the iPhone the app bar sat at the bottom as the Mac's does at the top: the apps that are open as tabs, the current one by name, then **+** to open another and the assistant (spec 9.6, after `iphone-chat.png`). Looking at the mockups for the iPhone Duo, Aaron was not happy with it: "I feel like we need a different mechanism for navigation here. I wonder if a tab bar makes more sense." What does the iPhone show?

## Decision

**On the iPhone, the bar is a tab bar of the org's apps, and it shows on an app's first screens only.** Aaron chose this on 2026-11-25, from two ways of drawing it.

- **The tabs are places, not open apps.** Each of the org's apps is a tab, an icon over its name. There is nothing to open and nothing to close, so **+** is gone. An app keeps its own place while another is up: coming back to Chat finds the conversation that was left.
- **What is unread shows on the tab,** as a count on the icon's corner.
- **The bar gives way on a pushed screen.** An app's first screens (its places and its lists) have the bar. A conversation, a ticket, an issue, a document or a file comes in over them and takes the whole screen; going back brings the bar back. What is being read or written gets the room, which matters most on the Duo closed, 678 px tall. The other way drawn kept the bar on every screen; Aaron chose this one.
- **The assistant is a round button of its own, after the tabs** (Claude). It is not a place, and iOS puts search beside a tab bar in the same way.
- **Five tabs at most** (Claude). With a sixth app, the fifth tab is More, which lists the rest and counts what is unread in them. Later phases bring a sixth.
- **Only the iPhone's layout has it.** The iPad, and an iPhone wide and tall enough for two panes (the Duo open and sideways, 0123), keep the Mac's bar at the top.

## The look, and what draws it

**The app's bar on iOS will be the system's own.** Aaron decided on 2026-11-25 that top-level navigation on iOS uses native components: a `UITabBarController`'s bar, not CSS. `TabBar` in `packages/ui` is therefore Storybook's stand-in for it, so that the mockups show the screens as they will be.

The stand-in follows the Human Interface Guidelines' "Tab bars", read through Xcode 27.2's documentation on 2026-11-25:

- **The bar floats over the content** at the foot of the screen, as a capsule set in from the edges, on a material the content shows through. A list runs behind it and ends with room for its last row to scroll clear.
- **The assistant is a round button of its own at the far end,** where iOS puts a search tab.
- **Icons are one colour, over a label.** The current tab is in the accent colour on a soft lozenge; the app glyphs' colours are not used. The guidance prefers a bar of one colour over colourful content.
- **What is unread is a red oval** on the icon's far top corner.
- **More is to be avoided** where it can be; it stays as what happens at a sixth app.

**What is approximate in the stand-in:** the material is a tint and a blur, and Liquid Glass bends and lights what is behind it; the icons are Lucide's outlines, lightly filled when current, not SF Symbols; with Reduce Transparency the bar is solid.

## Why

- **Open and closed are the Mac's ideas.** A window has room for a row of tabs and a reason to close one. A phone shows one app at a time, and a person there goes to a place; whether it was "open" means nothing to them.
- **The bar of open apps did not hold up at a phone's width.** With every app open, its tabs ran into **+** and the assistant; the first mockups on the Duo showed it. It was made to scroll and fade the same day, and that fix stays until the tab bar is built, but it is a patch on the wrong idea.
- **It is what the platform does,** so it needs no learning: fixed places along the bottom, a count where something waits.
- **Giving way on a pushed screen** is what Messages and Mail do. On the closed Duo, a ticket with the bar showed one line of the customer's message; without it, two and the reply box.

## What is built, and what is not yet

- `TabBar` (`packages/ui/src/shell/TabBar.tsx`) is the stand-in, with stories and their tests: the tabs, the counts, More, the assistant, and that each is at least 44 px each way.
- `Shell` takes `phoneBar`, what stands in the bar's place on the iPhone, or nothing. The mockups under **Mockups / Phone tab bar** use it to draw the other mockups' own screens with the tab bar, and pushed screens without.
- **The shell still shows the bar of open apps on the iPhone,** and its stories and baselines are unchanged. Step 5 makes the tab bar the iPhone's bar, drops the bar of open apps there, and has the shell itself know when a screen is pushed. The mockups set that by hand.

## Open, for step 5

- Whether an app's places screen (Mail's mailboxes, Issues' views, Docs' spaces) and its list are both "first screens". The mockups give both the bar.
- Where the person's picture, their orgs and Settings are reached from, when Home is not up. Today they are on Home (0120's mockups).
- Tapping the current tab: the mockups do nothing. The platform's habit is to go back to that app's first screen.
- **Hidden or minimised on a pushed screen.** Aaron chose the bar giving way. The guidance says to keep the tab bar in sight as people move through an app, and iOS can shrink one to the current tab alone, a round button at the near corner. One story draws that, named as the alternative, over a file. Over a screen with a box to write in at its foot the buttons would lie on the box, and even over the file they lie on its Share button; so it only suits screens that are read. Aaron chooses.
- **The Duo's bar is not along the foot.** Apple's "Designing for iPhone Duo" says that on the outer display, and on the inner one in landscape, the system puts toolbars and the tab bar down the trailing side. The closed-Duo stories here draw a bar along the foot, or none, and say so; they are not redrawn until a spike on the device shows what the native bar does there.
- **How the native bar and the web view meet:** who knows that a screen is pushed, how the content is inset under the bar, and what the bar's counts read from. The spike settles these too.

## Consequences

- Spec 9.6 and the plan's step 5 say this.
- `iphone-chat.png` in `docs/design` shows the bar of open apps; the stories are the mockup now.
