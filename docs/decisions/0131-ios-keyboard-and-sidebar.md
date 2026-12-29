# 0131: On iOS the page ends at the keyboard, and the list of two columns is a panel of its own

- **Date:** 2026-11-26
- **Status:** The sidebar's look and colours are Aaron's ask, 2026-11-26, and the list over what is chosen upright his ask, 2026-11-27. The keyboard is the plan's step 5. How both are built is decided by Claude, as delegated.
- **Spec sections:** 9.6, 9.7
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0125](0125-ios-chrome-spike.md), [0127](0127-ios-navigation-stack.md), [0128](0128-ios-split-view.md)

## Question

The plan's step 5 asks that, on iOS, what is being written stays above the keyboard and the pane behind keeps its place. As it was, the web view filled the screen and WebKit scrolled the whole page up under the system's bar to bring the composer into sight. The bar stayed where it was, the conversation's latest messages went up behind it, and the page had to be scrolled back when the keyboard went.

Separately, Aaron found that in two columns, on the iPhone Duo's inner display held sideways and on the iPad, the list and what is chosen beside it were both plain white. Nothing set the list apart. He first asked for the list to have the tint of the system's bar over its whole height, inset from the screen's edges, with rounded corners and a drop shadow, "so it looks like it's sitting on top of the view to the left of the detail view". On seeing it he asked for the theme's colours instead, and corners that match the device's.

## Decision

### The page ends at the keyboard

Each page's web view ends at the top of the keyboard, by UIKit's keyboard layout guide, rather than at the foot of the screen. Its bottom safe area is not counted while the keyboard is up: the keyboard covers the home indicator. With the keyboard down the guide is at the screen's foot, as before.

So WebKit has nothing to scroll. The page is shorter, its own layout keeps the composer at its foot and the latest messages above it, and the system's bar does not move. The same holds for the sheets of 0129, a mail being written and Settings. When the last org is removed and the page goes back to Tauri's own view, it is placed by its frame again.

WebKit's own bar above the keyboard (the arrows between fields and Done) stays: removing it needs WebKit's private interface.

### The list is a panel over the screen

In two columns the list column draws a panel a little in from the column's edges, 10 points, with a slight shadow. The list's whole stack is inside the panel, its bar too. The list's page draws no ground of its own there, and the bar has none: the bar, the page and the panel are one colour (Aaron, 2026-11-27).

At first each of the list's screens drew the panel itself. Going back by the edge swipe, the panel slid away with the screen, and the one under it slid in with a panel of its own, which broke the look of a sidebar standing still (Aaron, 2026-11-27). Now the panel stands still and the screens slide inside it, clipped to its corners, as in the system's own sidebar. Each screen is the panel's colour and opaque, so one sliding over another hides it.

The colours are the theme's (Aaron, 2026-11-26). The whole screen is one colour: the colour of what is chosen, when it has content, which is the theme's tile. The panel is the theme's contrasting colour, its workspace, as the Mac's window is round its tiles. So the page tells the shell three colours with its tint: the accent, the ground and the sidebar's. The gate takes each only as six hex digits, as it takes the accent (0126). Until the page has said them, the shell uses the system's background colours. The first round used the system's secondary background for the panel, and a white screen beside it, whatever the theme.

The panel's corners are concentric with the screen's own, by UIKit's corner configuration (`containerConcentric`), as the system's floating panels are. A fixed radius of 24 points did not match the iPhone Duo's corners. A corner far from the screen's corners is never sharper than 12 points.

The first attempt was the system's own sidebar background (`primaryBackgroundStyle`). It gave the tint over the whole column, but not a panel: iPadOS draws a sidebar floating only while it is laid over the detail, not tiled beside it, as 0125's two columns are. So the panel is drawn by the shell.

### Upright, the list slides over what is chosen

Held upright, on the iPad and on the iPhone Duo's inner display, the list was a whole screen away: the Duo upright was one column, the list a screen under what was chosen, and on the iPad the list took a column's width from it. Aaron asked that it slide over what is chosen instead (2026-11-27), as the system's sidebar does on an iPad held upright.

So the room now has three arrangements, not two:

- **One column** under 600 points wide or 500 tall: the iPhone, either way up, and the Duo closed.
- **Beside,** wider than tall and at least 700 wide: the Duo opened like a book and the iPad on its side, as before.
- **Over,** otherwise: the Duo's inner display upright (669 × 951) and the iPad upright. What is chosen has the whole width. The list slides over it, by the sidebar button at the start of its bar or a swipe in from the leading edge, and goes by a tap or a swipe on the dimmed screen beside it. It is shown while nothing is chosen, so the screen is never empty, and goes once something is chosen, as in the system's own apps.

The page is told two columns in both of two, and draws them alike: only the shell lays the list over or beside.

The list over what is chosen is the shell's own, not the split view's overlay. The first round used the overlay, and three things were wrong with it (Aaron, 2026-11-27):

- iPadOS draws its own glass behind an overlaid column, a block round the panel over what is chosen. There is no public way to turn it off, and clearing the views round the column did not reach it.
- With the overlay put away, the list's page was out of the window. A page out of the window draws no frames, so the main page did not say its stack: a thread did not slide in, and going back showed the thread again before the conversation.
- The split view changed how it showed its columns as the screen turned, and Mail's message was sometimes left under the list.

The second round kept the system's split view for the list beside what is chosen, and laid the list over it in a drawer of the shell's own. Mail and Docs still went wrong after a turn from upright to on its side (Aaron, 2026-11-27): the split view said the list stood beside what was chosen, but left what was chosen at the screen's whole width under the list, so its page was laid out wider than it was seen, its start hidden under the list. Laying the split view out again did not move it.

So the split view is not used. Each tab's room lays out its columns itself: one stack in one column; in two, the list's panel and what is chosen. Beside, the panel stands in the first column, 320 points wide, and what is chosen has the rest. Over, what is chosen has the whole width and the panel slides over it. Each column's frame is the one it is shown in, so its page is laid out at the width it is seen at, whatever the turns before. The panel stays in the window when it is put away, off the screen's edge, so the list's page keeps drawing; there it is out of VoiceOver's reach. Behind the panel when it is out the screen is dimmed evenly, and only the panel is drawn, with no ground round it. VoiceOver reads only the panel while it is out, and its escape gesture puts it away. A tap beside the panel puts it away, as does a swipe there toward the edge. A swipe on the panel itself is the page's, as a swipe across a mail is, or goes back in the list. In two columns the room's size class is regular, and in one compact, as the split view's was.

Choosing in the list puts the panel away, also when what is chosen is what is already open, which leaves the page's location as it was. So the stack the page tells the shell counts the person's choices in the list (`chosen`), and a new count puts the panel away. The stack also carries the sidebar button's name for VoiceOver (`sidebar`), from the page's strings; the gate checks it as a title.

### Going back shows what was there

Going back by the edge swipe, the screen gone back to showed its picture, then flashed as its page drew it again from nothing (Aaron, 2026-11-27). A screen under another left the data it watches when it went back into the stack, and took it up again when it came back, so it was read anew. In Docs, a folder under another is watched for as long as it is in the stack. Its watch passes to the page's front at once, as a query let go of is now kept until the end of the task that let go of it. A screen that takes the query over in the same update has its result at once, not after a watch of its own.

### The panel floats beside what is chosen too

Beside, the panel stood in a column of its own, with the screen's ground round it, and what is chosen began past it (Aaron, 2026-11-27). The bar of what is chosen ended at the panel's edge, so the panel did not seem to float over the screen, and a screen sliding in or out of what is chosen was cut off at that edge. So nothing is drawn round the panel, beside as over. Beside, what is chosen has the room's whole width under the panel, with its content inset past the panel by the safe area (`additionalSafeAreaInsets`), as the system's sidebar does. Its bar and its screens, as they slide, pass under the panel.

### Pages keep clear by UIKit's safe areas

WebKit's `env(safe-area-inset-*)` did not give a page the safe areas UIKit gives its web view (Aaron, 2026-11-27). It ignored the inset past the panel, so what is chosen was drawn under the panel. On the iPhone Duo it kept the side bar's width in the panel, where there is no side bar, so the list was narrower than its panel. Upright, after a turn, it kept that width again, and left out the tab bar, which then covered Mail's reply field. So the shell works out each page's safe areas itself and tells the page with its surroundings, whenever the page's screen is laid out again: its screen's safe areas, less how far the web view stands in from each of the screen's edges. Not the web view's own: turned from on its side to upright, UIKit left those of the page's holder as they were beside the panel, so the conversation kept the inset past the panel upright and no room for the tab bar (Aaron, 2026-11-27). The page names them as `--cl-system-top`, `-right`, `-bottom` and `-left`, which the shell's styles already take before WebKit's own, as a story does. Until the shell has told the page, the page keeps WebKit's. The web view ends at the keyboard, so with the keyboard up its safe area at the foot is nought. UIKit itself gives the list's stack, in its panel, the room of the Duo's bar down the far side (the vertical bar's safe-area inset), though the panel stands well clear of that edge, so the list still ended short of its panel on the Duo (Aaron, 2026-11-27). In the panel the page's sides are kept clear only of what the window keeps clear at its own edges.

### A screen with no picture is drawn as it comes in

Going back in the list to a screen that had no picture of its level showed the screen empty as it slid in, then the level being left, and only then its own (Aaron, 2026-11-27). This happens to a screen the stack was made with and never shown, such as one under the list when the app opens, and to one whose picture was taken at another size before a turn. Such a screen now has its page told it was gone back to as the screen begins to come in, or as a swipe back is let go of and not called off. The page is put in it out of sight and shown once it has drawn the level, so the screen shows its own ground while the page draws, and never the level before. A screen with a picture is unchanged: its picture shows as it comes in, and the page is told once it is in.

### A swipe back does not press what it began on

A swipe back that began on a row went back, and also chose that row, which put the screen back again (Aaron, 2026-11-27). The system's swipe back from anywhere on a screen (`interactiveContentPopGestureRecognizer`) did not call off the touch in the web view under it. The web view moved with the finger, so to the page the touch had not moved, and its lifting pressed the row. Each stack's swipe now calls off the touches in the view it is on (`cancelsTouchesInView`), as the swipe from the edge does.

## Consequences

- The UI test types in a conversation on each simulator with the keyboard up. It checks that Send and the end of the page are above the keyboard, the latest message is in sight between the bar and the composer, and the bar has not moved. It checks the same after the keyboard has gone. The Duo's simulator shows no keyboard of its own (0125), so there it is checked on Aaron's Duo.
- On the iPad the keyboard is put away by its own key, and on the iPhone by WebKit's Done.
- Pictures of two columns, on the iPad upright and on its side, show the panel.
- The UI test walks Mail upright on the iPad with the list over it: out while nothing is chosen, gone once the mail is, back by the button, away again when the open mail is chosen, and the mail the screen's width when turned upright again.
- The contract's examples include a stack with a count of choices and the sidebar's name, and refuse one without a count and a name with a line break.
- The shell model's tests check the arrangement for the iPhone, the Duo in each pose and the iPad each way up.
- Checked on the iPad simulator: what is chosen is clear of the panel beside it and fills the width under the list upright; a back in the list to a screen never shown slides it in drawn, with no flash of the level left; and a swipe back that begins on a mail goes back without opening it. The swipe was driven by a throwaway UI test, not the walk.
