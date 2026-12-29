# 0128: On a wide screen each app's list stands beside what is chosen in it, in a second web view

- **Date:** 2026-11-26
- **Status:** The design is 0125's, with Aaron's answers to it, and his "Start on the split view work", 2026-11-26. How it is built is decided by Claude, as delegated.
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0125](0125-ios-chrome-spike.md), [0126](0126-the-ios-shell-plugin.md), [0127](0127-ios-navigation-stack.md)

## Question

0125 settled the shell on a wide screen, the iPhone Duo opened like a book and the iPad: a split view of the system's, its list beside what is chosen, each column a web view of Tauri's making. One column under 700 points wide or under 500 tall, two otherwise. Aaron's answers to it stand:

- The tab bar stays in place on a pushed screen, "for now".
- A third level lives inside the detail page.
- The list stays in sight beside what is chosen.
- The iPad is treated as the Duo's inner display is.

0127 then built every width as one stack, with one web view moving to the screen in front. Aaron used it on the Duo opened, and saw no list beside a message, only "a view I have to swipe back to". How does a tab become two columns, with a second web view, without the two drawing different things?

## Decision

### A tab is the system's split view

Each tab holds a `UISplitViewController` in its double-column style, with three navigation controllers: one for one column, holding every level, and one for each of two columns. The shell tells the split view which by its horizontal size class, which it sets itself. It is two only where the room allows two and the app has said where its detail column starts. So Home and Search, which have no list and item, stay one column at every width.

The room is the window's size, never the column's, so that a bar or a column changing does not change how many columns there are. Two from 700 by 500 points, as 0125 measured, and the page hears it as `columns` with the rest of its surroundings.

The list stays in sight, as Aaron answered. The system's button and gesture that put the first column away are off, and the columns tile.

### The main page decides every level; the detail page draws its column's

The main page is the one 0126 has. It goes on describing the tab's whole stack, and now says where the detail column starts: at the app's first level that is something to do (a mail, a conversation, a document, an issue), or past every level while nothing is chosen. In two columns the main page draws only the list's levels. The bar's items, Ask and the person, stand over the list alone.

The detail page is a second window of Tauri's, `detail`, at the app's own page with `#detail` on its address. Rust opens it once the main page has begun to watch the shell. The Swift plugin knows it by its address when Tauri hands its web view over. It hides the window Tauri made for it, gives the main window back the keyboard, and puts the web view in the detail column.

The detail page runs the same app in its detail role. It sets no tabs, hears no choice from the bars, sets no menu and shows no notifications. It follows the main page's org without remembering it. It draws only the levels from the detail column's start.

### The two pages keep to one place over a channel

The pages share an origin, and speak over a `BroadcastChannel`. Each app writes where it is as a location (for Mail: the place, whether Quarantine shows, whether the list is browsed, and what is chosen) and takes itself there again by `go`.

- The main page says where the app in front is whenever that changes. The detail page goes there.
- What the person does in the detail column changes the detail page's location, and the main page follows.
- Each page keeps the location it last knew of the other, so neither echoes back what it was told. The detail page tells only a change from its own last render: sent somewhere, it is still where it was until it has drawn again, and that is no move of the person's.
- What only the main page does (opening something in the app that shows it, or starting a conversation about mail) the detail page asks the main page to do.

Both pages check what they read from the channel as they would anything that arrives.

### The detail column waits for its page

The system shows what is chosen only once the detail page has drawn it. The detail page says which levels it has drawn by its own command, `detail_drawn`, and covers its column with a picture before it shows another level, by `detail_cover`, as the main page does with `cover`. A column whose page does not say so within a second shows what the page has, as a cover is taken away after a second in 0127. With nothing chosen, the column shows the system's empty view, in the app's words.

Going back in either column tells the main page, with the levels left counted through the whole stack: the detail column's come after the list's.

### Each page is held in a view of ours

On iOS, wry makes a web view the window's size and never resizes it, and tao's view makes itself the window's size at every layout. Neither can stand in a column. So each page's web view is taken out of the view Tauri made it in and put in a holder of ours, which takes the size of its screen. Tauri's view keeps the main page only while there are no tabs, as before anyone has enrolled.

A web view out of the window draws nothing: WebKit stops its frames. So the detail page always waits in its column's screen in front, under the empty view while nothing is chosen, or under a picture of what was chosen before. It draws what is chosen there, and only then is a screen pushed for it.

### Going back is counted in its column

As a tab is chosen, each of its stacks says it has shown its screen in front, as if the person had gone back. In one column that stack holds every level, so its count says nothing was left. In two, the list's stack holds only the list's levels. So going back is a column showing fewer screens than its own levels, and the levels left are counted through the whole stack from there.

### Behaving as Apple's apps do (Aaron, 2026-11-26)

Aaron used the first build on his Duo and found four ways it did not behave as people expect on iOS. His answers, and what was built:

1. **Choosing another item replaces what is beside the list, in place.** In Chat each conversation slid in from the edge. Now a column whose first screen is another shows it without a slide. Only a screen pushed over one kept, such as a thread over its conversation, slides in.
2. **Going back in the list's column leaves what is chosen beside it.** In Mail, going back from the inbox to the mailboxes took the message away. Now Mail, Docs and Issues keep what is chosen as a level after the list's, and the shell tells the app when the person went back in the list's column, so the app keeps it. In one column, going back still leaves it. Going into a mailbox in the list's column is a screen pushed there, as in Apple's Mail.
3. **In two columns a tap chooses.** In Docs a tap opened the document or showed the file. Now it chooses it, and its details show beside the list. A folder is still a place to go into.
4. **Making something new is an item of the system's bar.** On the Mac it is a menu command, and iOS has no menu bar. Chat has a compose item for a new message, Docs an add item for a new document in a folder the person may add to, and Issues an add item for a new issue once there is a list. Mail's compose item comes with compose as a system sheet, since a compose window cannot open on iOS.

### The gate knows which page sent what

Rust's gate takes `detail_watch`, `detail_cover` and `detail_drawn` from the `detail` window alone, and every other command from `main` alone. Both windows have the shell's capability.

### Which apps are two columns

An app is two columns once it has a location and `go`. Mail is first; Chat, Docs and Issues follow in the same change, each by its own location. Until an app has one, it stays a single stack at every width.

## Consequences

- The Duo opened and the iPad show the list beside what is chosen, as 0125 found and Aaron asked.
- Two pages run the app at once, in two web views for the whole app, as 0125 chose. Each is about 95 MB in the simulator (0125). Memory on a device is still to be seen. If it proves too heavy, 0125's fallback stands: one web view, and one column at every width.
- A third level, such as a thread, lives inside the detail column's stack, as Aaron answered.
- The UI test checks, on a simulator wide enough, that the column beside the inbox says nothing is chosen, and that a mail opens beside the inbox, which stays in sight, upright and on its side.
