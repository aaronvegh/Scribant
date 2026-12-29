# 0125: Spike 5: iOS's own bars around the web view

- **Date:** 2026-11-25
- **Status:** Spike passed. Decided by Aaron, 2026-11-25: the system's bars and split view on iOS and iPadOS, with a web view for each column; his answers are below. The technical parts are Claude's, as delegated.
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, Spike 5, before step 5
- **Builds on:** [0006](0006-ios-app-shell.md), [0121](0121-the-ios-app.md); decisions 0123 (the iPhone Duo) and 0124 (the iPhone's tab bar) are on the branch `phase-3/duo-mockups`

## Question

Aaron wants iOS's own components for navigation at the top level (2026-11-25). Apple's guidance for the iPhone Duo makes that close to a requirement: the system stands the tab bar, navigation bar and toolbar down the side of the display in some poses, and does it only for its own bars. Can a `UITabBarController` and `UINavigationController` stand round Coldline's web content, and what must the web layer and the native layer tell each other?

## What was tried

`spikes/5-native-chrome`, in the simulators of Xcode 27.2 (iPhone 17, iPhone Duo and iPad Air 11-inch, all iOS 27.2). Its README says how to run it.

- A small UIKit app: a tab bar controller, a navigation controller in each tab, and every screen a view controller with a `WKWebView`. Pages stand in for Coldline's screens. The page describes its bar in a message; the native side builds real bar items and reports taps back.
- Two ways to hold the web content: a web view for each screen, and one web view shared by every screen and moved to the one in front.
- Two ways to show two panes: a `UISplitViewController` with a web view in each column, and one page drawing both panes.
- Then the same containers round the real Coldline app. A library loaded into the simulator build took Tauri's web view out of Tauri's view controller and put it in a tab bar controller. The app itself was not changed.

No command sets the simulated Duo's pose. Device Hub has buttons for it, and `pose.sh` presses them, so every pose was reached without a hand.

## Result against the plan's test

Evidence is in `spikes/5-native-chrome/evidence/`.

| | Condition | Result | Evidence |
|---|---|---|---|
| 1 | Tab bar from JavaScript, with counts; down the side on the Duo closed and open in landscape, along the bottom elsewhere | **Passed** | `duo-closed-1-list`, `duo-open-landscape-1-list`, `duo-open-upright-1-list`, `iphone17-1-list` |
| 2 | Back, the swipe from the edge, a title and items from JavaScript, overflow, taps reported | **Passed** | `iphone17-swipe-back-midway`, `iphone17-shared-swipe-back-midway`, `iphone17-walk-3-tapped`, `duo-closed-2b-item-prefers-tabs` |
| 3 | A screen for a task minimises the tab bar | **Passed on the Duo.** On other iPhones only in part | `duo-closed-5b-item-inner-scroll-insets-never`, `iphone17-minimize-1b-scrolled-down`, `iphone17-2b-item-hide-on-push` |
| 4 | The keyboard | **Passed on the iPhone 17.** Not seen on the Duo | `iphone17-keyboard` |
| 5 | Safe areas, and a web sheet and menu under the bars | **Safe areas passed. A sheet or menu drawn by the page failed** | `iphone17-5b-…`, `duo-closed-5b-…`, `iphone17-5-websheet`, `duo-closed-5-websheet`, `iphone17-5-webmenu`, `iphone17-5-nativesheet` |
| 6 | Two panes in landscape on the Duo's inner display, one upright | **Passed both ways** | `duo-open-landscape-6a-split-view`, `duo-open-landscape-6b-one-web-view-two-panes`, `duo-open-upright-6a-split-view` |
| 7 | Partly folded | **Passed** | `duo-partly-open-landscape-6a-split-view`, `duo-partly-open-landscape-6b-two-panes`, `duo-partly-open-upright-6b-two-panes` |
| 8 | The cost, and Tauri | **Measured; one shared web view is the only one that fits** | `iphone17-push-blank-while-page-loads`, `tauri-iphone17-1-wrapped`, `tauri-duo-closed-1-wrapped` |

**The spike passes: the system's bars work round web content, in every pose of the Duo.** What follows is what each condition showed.

### 1. The tab bar

- Five tabs, their titles, symbols and counts set by a message from the page. A tab that stays keeps its screens when the list changes.
- The Duo closed is 466 × 678 points at 3×, which confirms the sizes in 0123. There the tab bar is a column on the trailing side, under the status bar and above nothing else, with the screen's items above it. The same when the inner display is in landscape (951 × 669). Upright (669 × 951) the bars are horizontal again.
- The app was moved from the outer display to the inner one while running, and resized without being restarted (`duo-opened-while-running-item`).
- A sixth tab becomes "More" on the iPhone 17. On the Duo closed all six fit in the column.
- On the iPad the same code gives the tab bar floating at the top.

### 2. Navigation

- A pushed screen gets the system's Back. The swipe from the edge follows the finger, with web content on both sides.
- Items appear with their symbols, in the page's groups. When room is short the system moves items into its "…" menu, lowest priority first. The menu was seen to appear; it was not opened.
- A tap reaches the page as a message.
- A bar item needs an SF Symbol's name. Coldline's icons are Lucide's, so each item and tab needs a symbol chosen for it.

### 3. Minimising the tab bar

- **On the Duo, the system does it.** A screen that says it is for a task (`verticalBarCompressionBehavior = .prefersBarItems`) keeps its items, and the tab bar shrinks to the current tab alone. Without that, the tab bar stays whole and the items go into the menu.
- **On other iPhones there are two system ways, and neither is quite that.** The tab bar minimises as the page scrolls down, but only when the document itself scrolls in the web view's scroll view. Coldline's panes scroll inside the page, where the system cannot see them. Or a pushed screen hides the tab bar altogether (`hidesBottomBarWhenPushed`), which is what Aaron chose in 0124.
- Going back restoring the bar was seen for the scroll case. It was not looked at for the others.

### 4. The keyboard

On the iPhone 17 the field at the foot of the page stays above the keyboard, and the bars do not move. On the Duo the simulator showed no software keyboard, so it was not seen there.

### 5. Safe areas, sheets and menus

- **One rule works:** the web view fills its screen edge to edge, its scroll view is not inset (`contentInsetAdjustmentBehavior = .never`), and the page keeps clear of the bars by `env(safe-area-inset-*)`. The Duo's side bar arrives as an 84-point inset on the right. Left to its default, the scroll view is inset as well and the page is inset twice.
- **A sheet drawn by the page is wrong.** The system's bars are above the web view, so they stay lit and in front of the page's scrim, and on the Duo the side bar covers the sheet's edge. Two things work instead: the page asks for the bars to hide while its sheet is up, or the sheet is the system's with web content inside it.
- **A menu drawn by the page near the top is partly under the bar.** A menu that belongs to a bar item should be the system's, described by the page. A menu inside the content is not affected.

### 6. Two panes

- **A split view** gives Apple's own arrangement: the list's controls above the list, the detail's down the side. Upright on the inner display it shows one pane without being told, which is Aaron's rule in 0123. It needs a web view in each column.
- **One page drawing both panes** also works. The bar belongs to the whole screen, so the detail's items are in it and the list's controls stay in the page, at the head of their pane.

### 7. Folding

- The app is told. `reservedRegions(kind: .division)` gives the fold as a rectangle, 40 points across the middle, with a flag for whether it is in force. It is in force only when partly folded. The cameras come as `.occlusion` regions.
- A split view moves its columns to the two halves. A single column does nothing, and text runs across the fold.
- A page that fills the screen needs the rectangle and the flag, sent again whenever they change, to put its own divider there.

### 8. The cost, and Tauri

| | A web view for each screen | One shared web view |
|---|---|---|
| A pushed screen ready | 0.8 to 2.0 s, and blank while it loads | 2 to 160 ms |
| Web processes | one for each screen alive | one |
| The swipe back | both screens live | the screen beneath is a picture of itself |

These are the simulator's figures for a page of a few lines. Coldline's page is the whole React app with its bridge and its state, so a web view for each screen would start the app again on every push. **Only one shared web view fits Coldline**, and it is what Tauri gives.

With one web view, a screen that is not in front holds a picture taken as the web view left it. The push, the swipe back and a system sheet were all done this way and looked right.

**Tauri allows it.** Tauri's window holds a `TaoUIViewController` whose view holds the `WKWebView`. In the real Coldline build, the web view was taken out, put inside a navigation controller in a tab bar controller, and the app carried on: the enrolment screen showed, and `accounts` answered through Tauri's bridge. The Duo then stood the bars down the side of the real app. In the product a Tauri plugin in Swift would do this; it is handed the web view and the view controller.

## What was not seen

- A real device. Nothing was signed; the README has the steps for Aaron's Duo.
- Right to left, VoiceOver, Dynamic Type, and two apps sharing the inner display.
- What Tauri's own view controller did for the app that is lost when it leaves the window. Nothing broke in a minute's use.
- The page's place in a list when coming back to it. The stand-in pages draw again from the top.
- In the split view partly folded, the list column's web view drew at the wrong scale. Not looked into.
- A bottom toolbar under a tab bar: its items did not show, and it was left.

## On Aaron's iPhone Duo, 2026-11-25

Aaron ran the spike on his own Duo the same day. What he saw replaces the simulator's word where the two differ.

- **Passed on the device:** every tab bar arrangement; the keyboard, the same in each pose; the swipe back, which he called perfect; the fold's region when partly folded.
- **The bars jumped on opening an item.** The page described the new screen's bar only once the screen had arrived. Sent with the push, the bars moved with the screen, and he saw them animate well. **So what opens a screen must carry that screen's bar.**
- **Back from an item, the list flashed** with one shared web view: the web view arrived still showing the item. The list's picture now stays in front until the page has drawn the list. Not yet seen again on the device.
- **Two panes drawn by one page, with one shared web view, he rejected:** the list column went away after an item was chosen and did not return, and the change between sizes was slow and ugly. "A damn mess."
- **A split view of the system's, with a web view for each column, he chose:** "I want to keep the split view on landscape internal." Its one fault was that the detail flashed as it loaded, because each chosen item made a new web view. The detail column now keeps one web view for its whole life, loaded out of sight at the start; choosing an item draws it there, and the column is shown (or, on one column, pushed) only when the page has drawn it. The UI walk passes with it on the iPhone 17 simulator; on the device it is still to be seen.
- With a split view and one shared web view together the columns went blank. That pairing cannot work, and was Claude's mistake in the settings he was given.
- **One pane upright, two opened like a book.** The Duo's inner display is regular width both ways up, so the system's split view would show two columns in both. The spike's split view is told by the room it has: under 700 points wide or under 500 tall is one column. On the simulated Duo: closed (466 × 678) one column; opened as it opens from being held closed and upright (951 × 669) two; the inner display turned upright (669 × 951) one, with the system's Back to the list; the same with an item chosen, and through each change of pose (`evidence/panes-duo-…`). With the list put away on two columns, the system offers its button to show it again, and it stays put away through a change of pose until then. Aaron's "landscape" is that book-open pose.
- Each tab showed the same page at the same scroll position. The stand-in pages are one page; but where tabs share a web view, the page must keep each tab's own place.

**This overturned the first recommendation in one part.** Aaron's choice is the system's split view, so the app has a web view for the list column and one for the detail column, each living as long as its column, and not one shared web view. On one column the detail's web view is pushed over the list's, which needs no picture of the screen beneath. What that asks of Tauri, which was tried with one web view only, is not yet known: two web views of one app, both reaching the core. That is the next thing to try before step 5 is planned.

## The further step: two web views of the real app

Tried on 2026-11-25, after Aaron's choice. The real Coldline app, unchanged, in the simulator: a build for the simulator with a library loaded into it (`spikes/5-native-chrome/tauri-wrap/Two.swift`) that puts Tauri's web view in the list column of a `UISplitViewController` inside a `UITabBarController`, and makes a second web view for the detail. The app was enrolled in a server of the spike's own holding the small fixture org, on the iPhone 17 and iPhone Duo simulators; on the iPad simulator it was not enrolled. The plan holds the test.

| | Condition | Result | Evidence (`evidence/two-…`) |
|---|---|---|---|
| 1 | A second web view; a command answered and an event arriving in both | **Passed, by Tauri's own making.** A web view made in Swift **failed**: the app aborts | `iphone17-tauri-2-enrolled-one-column`, `iphone17-tauri-3-core-event`; the crash is described below |
| 2 | A choice travels from the list's page to the detail's; what each tells the bars reaches them | **Passed** by two routes; the page's own choosing needs the product changed | `duo-open-landscape-tauri-2-detail-under-the-list` |
| 3 | The cost of two web views, and of a third | **Measured** | the figures below |
| 4 | Where a third level lives | **A third web view works; the cheaper way was not tried** | `iphone17-tauri-4-third-pushed` |
| 5 | The front end as one column, as it stands | **In part.** Mail's detail exists already; the rest needs the product changed | `duo-closed-tauri-1-conversation`, `duo-closed-tauri-4-after-closing` |
| 6 | What breaks | **Nothing in the plumbing; the pages' fit does** | `iphone17-tauri-5-2-keyboard`, `-3-typed`, `-4-after-swipe`, `ipad-tauri-1-unenrolled-two-columns` |

### 1. A second web view

**Tauri makes one, on iOS, today.** The app already opens a conversation in a window of its own on the Mac (`open_mail_window`, `message.html`). The same command on iOS has Tauri make a second window with its own web view: `tao` puts the new `UIWindow` in the app's one scene, since Coldline does not declare more. The library took that web view out of its window, hid the window, made the first window key again, and put the web view in the detail column. Then:

- `accounts` answered in both web views, the same 345 characters.
- The core's `change` event arrived in both: after a message was posted to `#home` from another device, each had heard 23 events.
- A document opened in each over a channel of Tauri's (`open_document`, the editor's traffic): each got its own viewer and the document's state, 2441 bytes.
- Each web view has its own label, so the app's capabilities apply as they do on the Mac.

What Tauri does not offer on iOS is a second web view in the same window (`Window::add_child` is for the desktop, behind `unstable`). A window of its own for each web view, emptied and hidden, is the price: one hidden `UIWindow` for each.

**A web view made in Swift cannot use Tauri's bridge.** Made from the first one's configuration, it brings Tauri's scheme handlers and scripts, and the app aborts on its first request: `wry`'s handler takes every web view to be its own class and panics inside WebKit's call (`url_scheme_handler::start_task`). A bridge of our own through the plugin would mean serving the pages and carrying every command ourselves, which is Tauri's work done twice; it was not tried.

**A plugin is handed each web view.** Tauri calls a Swift plugin's `load(webview:)` for every web view it makes, so the product need not search the windows as the spike's library does.

### 2. A choice, and the bars

The list's page sent a choice three ways, and the detail's page had it by two that the product could use:

- **`BroadcastChannel`** between the two pages, which share an origin: arrived.
- **Through the native side** (a script message from one page, a script evaluated in the other): arrived. This is the route the bars need anyway.
- **Through the core** as an event from the page: not allowed by the app's capabilities, which let a page listen and not emit. A command that has the core tell the other page would do, and was not written.

Counts sent by the list's page reached the tab bar, and a title and two items sent by the detail's page reached its navigation bar, which on the Duo closed stood down the side.

The real list does not say what was chosen: the page opens its own reading pane. In the spike the conversation's id was read from the core and given to the detail. **The product's list must tell the native side instead.**

### 3. The cost

Simulator figures, on a Mac, for the app's real front end:

| | |
|---|---|
| A second web view asked for, to its page drawn | 0.50 to 0.57 s |
| A third | 0.56 s |
| Another conversation in the detail that is there, by loading its page again | 0.48 s, in sight |
| Memory for each web view's process (`footprint`) | 88 to 99 MB; the app itself 42 MB |

- **A detail loaded out of sight costs nothing in sight.** Half a second at the start, behind the list.
- **Another item must not mean another load.** `message.html` reads which conversation to show once, from its address; to show another the spike loaded the page again, and that is seen. The detail's page must take "show this one" while it runs. That is a change to the product, and what Aaron saw on his Duo with the stand-in pages (0.48 s of blank) says it is needed.
- **Each web view is the whole front end again:** about 95 MB. Two for every tab would be ten. **One list and one detail for the whole app, moved to the tab in front,** is two; a tab's own place is then kept by the page, as the first step found it must be.

### 4. A third level

A third web view of Tauri's making, pushed over the detail, drew in 0.56 s and reached the core. It costs another 95 MB and another page to write for each kind of level.

The cheaper way is for the detail's page to go deeper inside itself, with the system's Back as an item the page declares. It was not tried in this step. The first step's shared web view did the like within one tab, and Aaron saw its fault (the flash on going back) and not yet its fix. **This is the open part of the design.**

### 5. The front end as a column

- **Mail's detail is there already:** `message.html` is one conversation and nothing else, and showed a real one beside the list and, on one column, pushed over it.
- **No other app has such a page.** A conversation in Chat, an issue, a document and a file each need one, or one page that shows any of them by its address.
- **The list has no such form.** The first web view is the whole app; in the list column it drew Home as a tile with its own bar. A form of the app that is one app's list, with no bar of its own (the shell has `ownBar` for part of this), is to be written.
- **Neither page keeps clear of the system's bars.** The pages do not ask for the whole view (`viewport-fit=cover`) and do not pad by the safe areas, so the conversation's own toolbar lay under the navigation bar, its composer under the tab bar, and on two columns its leading edge under the list, which floats over the detail. Asking for the whole view after the page had loaded left `env()` at nought, and padding from outside did not move the page: the pages must do it themselves.

### 6. What breaks

- **The keyboard works in the second web view:** typed in the conversation's composer, which rose above it. **The swipe back** from the detail's web view showed the list's beneath, live, with the message posted meanwhile.
- **The app's one plugin of Tauri's** is for dialogs, and was not called.
- **On the iPad the list's page drew too small.** The page was wider than its column and the system shrank it to fit, as it does on the iPad and not on an iPhone. This is likely what the first step saw partly folded. A page that fits its column, or says `shrink-to-fit=no`, is the cure, untried.
- **Not seen:** the Duo partly folded with the real app; two web views editing one document at once; memory on a device; what the hidden windows cost over a long run.

## Recommendation

**The system's bars and its split view, with two web views of Tauri's making: one for the list, one for the detail.** This is Aaron's choice on his Duo, and the further step says the real app can do it.

- **A Swift plugin of Coldline's own** builds the tab bar controller, and in each tab a split view with a navigation controller in each column. One column or two is decided by the room there is, not by the system's size class: under 700 points wide or under 500 tall is one column, which makes the Duo's inner display one pane upright and two opened like a book (0123).
- **The core makes the two web views at the start,** as it makes a window on the Mac, and the plugin, handed each, puts it in its column and hides the window it came in. The detail loads out of sight.
- **Both web views are moved to the tab in front,** so there are two for the whole app and not two for each tab. Each page keeps every tab's place.
- **Sheets are the system's,** with web content. A third web view for a sheet is the simplest thing that works and is made when first needed.

### The contract

What a page tells the native side:

- **The tabs** (the list's page): for each an id, a title, a symbol and a count.
- **Its bar,** each page for its own column: a title; items, each with an id, a title, a symbol, a group, a priority, whether it is pinned and enabled, and a menu if it opens one; more items for the "…" menu; and whether the screen is for a task.
- **A choice** (the list's page): show this, with that screen's bar sent along, so the bars move with the screen (seen on Aaron's Duo).
- **Movement:** go back, present a sheet or dismiss it, hide the bars for a picture shown whole.

What the native side tells a page:

- **Show this** (the detail's page), and it answers when it has drawn, which is when its column is shown.
- A bar item or a menu's item was chosen; a tab was chosen; the person went back; a sheet was dismissed.
- Its surroundings: the safe areas, which edge the bars stand on, the size classes, and the reserved regions with whether each is in force.

The core stays the one source of what is true: both pages watch it, and a change reaches both.

### The fallback

**One web view, the system's tab bar and navigation bars, and no split view:** the first step's arrangement, with one pane in every pose. Take it if two web views prove too heavy on a device (memory on an older iPhone is the likely cause) or the pages for each column cost more than step 5 can bear. The Duo's inner display in landscape would then show one wide pane. The two-pane page inside one web view is not a fallback: Aaron rejected it.

## What it changes

- **Step 5 is larger than the plan says.** It gains the Swift plugin, the contract as commands and events in the bridge, a form of the front end that is a list and a form that is a detail for each app, and pages that keep clear of the bars by the safe areas. It loses the building of our own bars on iOS: there the page draws no app bar, no tab bar and no stack's bar.
- **`Stack` and `StackBar`** go from the iPhone's layout between list and detail, where the system now pushes one web view over another. Whether they stay inside the detail, for a third level, is the open part (4 above).
- **`message.html` and its like** must take another item while running, and must fit the view they are given.
- **The Duo's bar APIs are iOS 27.1's.** Coldline's minimum is iOS 26, so they are used behind `#available`. On iOS 26 the bars are simply horizontal.
- **The system's bars take a tint, not a theme,** and their symbols are SF Symbols: each app and each action needs one named.
- **The mockups of the Duo closed** show a bar along the bottom and must be drawn again with it down the side. The `TabBar` component stays as Storybook's stand-in.
- **A spike's worth is still unknown on a device:** memory, and the look of the detail when another item is chosen in the real app. Aaron has seen the stand-in only.

## Aaron's answers, 2026-11-25

The four questions this record left for Aaron, and what he said.

1. **The iPad has the system's tab bar and split view,** the same treatment as the Duo's inner display: "use the same tab bar treatment that we have on iPhone Duo's internal display." The Mac's bar, with Focus and Split, is not built for the iPad. This replaces the iPad's part of [0124](0124-the-iphones-tab-bar.md) and the plan's answer that the iPad has the Mac's layout with Split ([0120](0120-phase-3-scope.md)). Where the system puts the bar on an iPad, at the top, is left to the system.
2. **On other iPhones the tab bar stays in place on a pushed screen,** "for now". This replaces 0124's choice that it gives way there. The Duo shrinks it to one tab by itself.
3. **A third level is inside the detail's page,** with the system's Back: "go cheaper." It was not tried in the spike, so step 5 tries it first; a web view of its own is the fallback, which the spike showed to work.
4. **The list stays in sight on two columns,** "for now": the system's button and gesture that put it away are turned off.

Earlier the same day, on his Duo, he chose the system's split view with a web view for each column over two panes drawn by one page (above).

## Decision

**On iOS and iPadOS, Coldline's navigation at the top level is the system's:** a tab bar of the org's apps, and for each app a split view of a list and a detail, with the system's navigation bars. The page draws the content and describes its bar; the system draws and places the bar.

- **Two web views of Tauri's making serve the whole app,** one for the list column and one for the detail, each loaded once and kept, and moved to whichever tab is in front. A Swift plugin builds the containers and is handed each web view.
- **One column or two follows the room the app has:** under 700 pt wide or under 500 pt tall is one column. So the Duo closed, and its inner display upright, show one; opened like a book, and the iPad at most widths, show two.
- **What opens a screen carries that screen's bar,** so that the bars move with it.
- **The fallback,** if two web views do not hold up on a device, is one web view with the system's bars and no split view.

**The spike passed** its test in the simulators, and on Aaron's Duo for the stand-in app. Still unknown on a device: the real app with two web views, its memory, and the partly folded pose.

## For Aaron

Answered above. Nothing is open for him in this record.
