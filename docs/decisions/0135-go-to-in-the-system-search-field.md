# 0135: Go To on iOS is the system's own search field and list

- **Date:** 2026-11-28
- **Status:** Aaron chose the system's field on 2026-11-28 ("Native search field (Recommended)").
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0035](0035-search.md), [0078](0078-search-notifications-and-home.md), [0126](0126-the-ios-shell-plugin.md), [0131](0131-ios-keyboard-and-sidebar.md), [0134](0134-ipad-menu-bar-pointer-and-shortcuts.md)

## Question

On the iPad, ⌘K comes from the system's menu bar (0134). It opened the page's Go To, but the keys typed after it did not reach Go To's field. WebKit lets a field of the page take the keyboard only while WebKit handles a tap or a key press itself. A command of the menu bar is neither, and iOS has no public way to give the page's field the keyboard from outside. So the field showed a caret and took no words. On a hardware keyboard, Go To did not work.

Aaron was asked which form Go To takes on iOS:

- the system's own search field and list, which take the keys at once;
- or the page's Go To, opened only by a tap, with ⌘K left out on iOS.

## Decision

**Go To on iOS is the system's own search field over a list of matches.** The page still finds the matches, as it does for its own Go To on the Mac. The system draws them, takes the keys, and tells the page what the person does.

- **A new command, `go_to`,** gives the shell Go To: whether it is open, the field's name and placeholder, the words as it opens, and the rows in sections, with the row Return opens and whether matches are still on their way. The page gives it again as the matches change, and closed to take it away. It is the main page's alone.
- **Three new events:** `goToText` when the words change, `goToChosen` with a row's id, and `goToClosed`. The page acts on a chosen row as its own Go To does.
- **The rows are the same as the Mac's.** `switcherRows` in `@coldline/ui` builds them for both: recent searches with nothing typed, the matches with words, and last, always, the search of everything or Open Search. Each row has a title, where it is, and an SF Symbol for its kind. Its id is the row's key; a key the gate would not take goes as `row-N`.
- **Where it stands:**
  - **iPad:** a popover from the list's Ask, or from the bar's end where Ask is in the bar's overflow. ⌘K first brings the list out where it lies over what is chosen (0131), as Ask is the list's.
  - **iPhone:** a sheet, with the system's Cancel.
- **The keys are the Mac's:** the up and down arrows mark a row, Return opens the marked row (or else the top match), Escape clears the words and then closes, and ⌘K closes.
- **Closing:** choosing a row, a tap outside the popover, a swipe down on the sheet, or Cancel. A chosen row opens something beside the list or in another tab, so where the list lies over what is chosen, the list goes. Closed without a choice, the list goes back as it was before ⌘K brought it out.
- **The gate checks** the words' length and that they have no control characters, the label and titles, at most 4 sections and 100 rows, each id as a command id and unique, and that the default is a row.

The detail column's page has no Go To of its own: ⌘K is the main page's.

## Consequences

- **The contract changes together:** `go_to`, `ShellGoTo`, `ShellGoToSection`, `ShellGoToRow`, the three events and `ShellCommandItem.inList` change in the gate, the Swift model, the examples and the bridge.
- **The page's own Go To** stays for the Mac and for iOS's detail column, drawn from the same rows.
- **The simulator walk:**
  - On the iPad it opens Go To with ⌘K, types into the system's field, finds #home, closes it with ⌘K, opens it again and chooses #home, and checks #home is in front.
  - It opens Go To from Ask and finds Open Search.
  - The simulator's test runner sends no Escape or Return to the app, so those keys and the arrows were checked on Aaron's iPad, where they work (2026-11-28).
