# 0129: On iOS a mail being written and Settings are sheets of the system's

- **Date:** 2026-11-26
- **Status:** Aaron's answer, "System sheet", 2026-11-25. How it is built is decided by Claude, as delegated.
- **Spec sections:** 8.3, 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0047](0047-menu-bar-and-settings-window.md), [0075](0075-mail-compose-windows.md), [0121](0121-the-ios-app.md), [0125](0125-ios-chrome-spike.md), [0128](0128-ios-split-view.md)

## Question

On the Mac a mail is written in a window of its own (0075), and Settings is a window (0047). On iOS, Tauri gives each window a `UIWindow` of its own, laid over the app with no bar and no way to close it, so New and Reply All left the person stuck. Settings could not be opened at all: 0121 refused its window, and iOS has no menu bar to hold it. Aaron was asked how compose should appear on iOS, and answered "System sheet": as in Apple's Mail, it slides up over the app, and Cancel or a swipe down leaves it, with the question about the draft.

## Decision

### Each of Tauri's other windows is a sheet

The windows are made as on the Mac, by the same commands. The Swift plugin is handed each web view Tauri makes. Once it has an address it is either the detail column's page (0128) or another window's, and another window's is taken out of the `UIWindow` Tauri made, which is hidden, into a sheet of the system's under a navigation bar. 0125 found that a sheet drawn by the page is wrong, with the system's bars lit above its scrim, and that a system sheet with web content works.

The web view keeps Tauri's connection to its window, so the page in the sheet works as it does in a window on the Mac: what it says goes to its own window's label, and the gate treats it as it does there.

### The page decides when it closes

On the Mac a window's close button asks, and a compose window may ask about its draft first (0075). The sheet does the same. Cancel, for a mail, or Done, for Settings, which keeps each change as it is made, asks the page to close; so does a swipe down, which never takes the sheet away by itself. The page asks Tauri to close its window, which Tauri tells the compose page as a close asked for, as on the Mac.

### On iOS a window is kept, and its page goes

Tauri on iOS cannot let go of a window's web view, nor forget its label. tao reports a window destroyed only as the app ends, and Tauri lets go of both only then; closing a web view by itself is the Mac's alone. A closed window would keep its web view, and its sheet, and the next window of the same name could not be made.

So on iOS a window is never closed. There is one for compose and one for Settings. Opened, the window goes to the page asked for: the draft, or the section. Closed, it goes to a blank page, which frees what the page held. The shell watches each window's address: while it is a page of the app, its sheet is shown; at the blank page, the sheet goes. On the Mac nothing changes: a draft's window is its own, and closing destroys it.

The draft's question is an alert shown over the sheet in front, as the alert of the dialog plugin is shown over whatever is presented.

### Titles

A window on iOS has no title of its own. Each page also titles its document with what titles its window on the Mac, and the sheet's bar shows it: "New Message" until a subject is written, then the subject; Settings' section.

### Where they are opened

- Mail's New Message is the compose item of the system's bar, as Chat's, Docs' and Issues' ways to make something new are (0128). Reply All and Forward, which open a compose window on the Mac, open a sheet in the same way.
- Settings is opened from the person's orgs, under the bar's person item, since iOS has no menu bar (0120).

### On the iPhone Duo's outer display

There the system draws a sheet's Cancel or Done, and the status bar, in a bar at the trailing side, as it does for the app's own screens (0123). The sheet's page therefore sits inside the safe area at both sides, as a view of UIKit's would, so that bar covers none of it. The first run on the Duo found Cancel drawn over the page's Cc and Bcc. The simulator test finds Cancel and Done by names of their own (`sheet-cancel`, `sheet-done`), wherever the system draws them.

### An untouched mail asks nothing

Testing Cancel found that an untouched new mail asked whether to keep its draft, on the Mac too. The editor's empty document is one empty paragraph, and the length the validator counts (0027) gives a paragraph's end one character, so the check for words, which used that length, found some. Mail's composer, its reply box, its signatures and Chat's composer now ask whether the person wrote anything: text that is not only spaces, a mention or an image.

## Consequences

- Nothing on iOS opens a window that cannot be left.
- Up to two more web views are made on iOS, as 0125 planned for sheets, the first time each is needed. They are kept at a blank page while closed.
- An untouched new mail closes without a question, and an empty reply box keeps no draft.
- The UI test opens a new mail from Mail's bar and leaves it by Cancel, twice, and opens Settings from the person's orgs and leaves it by Done, on the iPhone, the iPhone Duo and the iPad. Over a pushed screen the Duo's minimised tab bar takes a first tap to open out, so the test taps a tab again when the first tap did not bring it to the front, as a person would.
