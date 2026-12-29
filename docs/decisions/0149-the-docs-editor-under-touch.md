# 0149: The Docs editor under touch

- **Date:** 2026-12-02
- **Status:** Decided by Aaron on 2026-12-02, after he tried the editor on his iPhone Duo: Undo and Redo lead the formatting bar and the system's undo reaches the editor; in two columns side by side the list slides away while the keyboard is up; Suggest Changes is a ticked item of the bar's "…" menu, with "Suggesting" under the title. Claude chose how to build them, and the fixes to the two faults he found, which Aaron delegates.
- **Spec sections:** 9.2
- **Plan:** phase-3-plan.md, step 11
- **Builds on:** [0126](0126-the-ios-shell-plugin.md), [0128](0128-ios-split-view.md), [0130](0130-ios-documents.md), [0131](0131-ios-keyboard-and-sidebar.md), [0132](0132-the-touch-idiom.md), [0139](0139-the-other-apps-under-touch.md)

## Question

Step 11 of the plan has the editor tried on a device before the rest of Docs' touch UI is built. Aaron wrote in a document on his iPhone Duo, closed, open and on its side, and found:

1. **No undo.** The formatting bar had no Undo, and iOS has no Edit menu without a keyboard. A shake did nothing.
2. **Choosing a paragraph style dropped the selection and the keyboard.** "Feels wrong."
3. **On its side, the list and the keyboard left the words a sliver.** "This is an issue in the other apps too."
4. **Editing and Suggesting took a whole row** at the top of the page, under the system's bar.
5. **The scroll indicator stood well in from the screen's right edge.**

## Decision

### Undo

- **In the bar.** Under touch, Undo and Redo are the first two buttons of the formatting bar, dimmed when there is nothing to undo or redo, as in the bar over the keyboard in Apple's Notes. They are there while suggesting too, when the bar's formatting is held back. On the Mac, ⌘Z and the Edit menu stay as they were.
- **A shake.** The editor keeps its own history, in Yjs, which undoes the person's own changes and leaves everyone else's. WebKit's undo, the one iOS asks on a shake, sees none of it. So the page tells the shell what the editor can undo and redo now, with the words to ask in, through two new commands of the contract, `set_undo` and `detail_set_undo`, one for each page. A shake asks as iOS's own does, in an alert with Undo, Redo when there is something to redo, and Cancel. The answer comes back to the page as the events `undo` and `redo`, and the editor undoes. When the editor is no longer shown, the page says there is nothing to undo, and a shake does nothing.
- **What does not reach it.** iOS's three-finger swipes and the iPad keyboard's ⌘Z go to WebKit's own undo, through the web view's content view, which Tauri creates and the shell cannot replace. ⌘Z still undoes, because the editor's own key handling hears it first. The three-finger swipes do nothing in the editor; the bar's buttons and a shake do the same.

### The paragraph's style

Under touch, the paragraph's style is a button in the bar, with the style's name, that opens the four styles in a row under the bar. Choosing one sets it and closes the row. Neither the button nor the styles take the focus from the text, so the selection and the keyboard stay. The pop-up list the Mac uses took the focus, which is why the keyboard went.

### The list beside, while typing

In two columns side by side (0131), while the keyboard is docked and up for the page of what is chosen, the shell lays the columns out as when the list slides over: the page has the whole width, and the list is away. It comes back as the keyboard goes. The sidebar button brings it over meanwhile. The shell does this, so it holds in every app. A floating or split keyboard leaves the columns as they were, since it leaves the page its height.

### Editing and Suggesting

In iOS's stack the page draws no Editing and Suggesting:

- **Suggest Changes** is an item of the document's "…" menu, ticked while on, for someone who may edit. An item of the "…" menu may now be ticked: the contract's `checked`, which an item with a submenu may not have.
- **Under the title,** the system's bar says "Suggesting" while suggesting, and for someone who may only suggest and comment. For someone who may only read, it says "Read Only". A level of the contract may now have a `subtitle`, one line like its title, which the shell gives iOS 26's navigation item.
- The page's header there holds only who else is in the document. With no one else, it takes no room.
- The formatting bar's note that only words change while suggesting is left out there, as the subtitle says so.

The Mac keeps its segmented control and its menu bar's Suggest Changes and Edit Directly.

### The scroll indicator

The web view's own scroll views inset their indicators by the safe area UIKit gives the web view, which on the Duo closed is 84 pt on the right for the system's bars down the side. The page already keeps clear of the system by the safe areas the shell tells it (0131), so the shell now takes the safe area away from the web view itself, and the indicator stands at the screen's edge.

## Why

- **Undo where touch can reach it.** A shake is iOS's own undo, and Aaron tried it first. Nothing else on an iPhone without a keyboard undoes, so the bar needs its own buttons, as Notes has.
- **The editor's history is the right one.** WebKit's undo would undo other people's changes as they arrive, which Yjs's does not. Routing the system's undo to the editor keeps one history.
- **The list steps aside only when it is in the way.** Beside the page, with the keyboard up, it takes width the words need. Over the page, or with no keyboard, it is where Aaron expects it.
- **The mode is a setting, not a control to look at.** Most of the time the person edits. A ticked menu item and a subtitle are how iOS shows such a state, and they take no room from the page.

## Consequences

- The contract has 22 commands, with `set_undo` and `detail_set_undo`; `ShellLevel.subtitle`, `ShellOverflowItem.checked` and the events `undo` and `redo` are added. The shared examples, read by the Rust and Swift tests, show each, and what the gate refuses: a subtitle of two lines, a ticked submenu, and undo words that are empty or a command sent from the wrong page.
- `UndoSystemProvider` and `useSystemUndo` in `@coldline/ui` tie an editor to the system's undo; the app gives them each page's shell.
- The story `Mockups/iOS Docs/Choosing A Style` chooses a style and checks that the text keeps its focus, and undoes it from the bar; `Suggesting` checks the subtitle and that the page draws no mode.
- `FormatButton` may be disabled.

## Amendment, 2026-12-02: one mode for both pages

On the iPhone Duo open, Aaron found that Suggest Changes did not take. In two columns the document is open in the detail column's page, and the item chosen from its bar goes there (0130), so only that page changed its mode. The list's page describes the bar, so the tick and "Suggesting" never changed, and the two pages disagreed. Whether changes are suggested is now part of Docs' location, which the two pages share (0128), so both follow the one choice. The list's page, which has no document open in two columns, takes what the person may do from their verbs for the subtitle and the menu, until it has the document's own answer.
