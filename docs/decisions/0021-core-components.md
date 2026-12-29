# 0021: The core components

- **Date:** 2026-11-13
- **Status:** Decided. Aaron left the technical choices to Claude; the look was reviewed batch by batch, and Aaron approved the components at the design review on 2026-11-14.
- **Spec sections:** 7.5, 9.2, 9.7

## Question

The plan asks for "about 20 core components" (spec 9.2, 11), but neither the spec nor the plan names them. Building the first batch also raised these questions:

- which components count;
- what a control's outline must contrast with;
- how tall a control is on a touch screen;
- how a story with an open popover is checked;
- how an option with a second line is named for assistive technology.

## Decision

**The components.** There are 22. They are chosen from the mockups in `docs/design/` and the view components that plugins use (spec 7.5). They are built in batches, and Aaron reviews each batch in Storybook.

| Batch | Components |
| --- | --- |
| Done before | Button, AppGlyph, Avatar, and the shell (decision 0020) |
| 1. Form controls | TextField (one line or several), SearchField, Checkbox and CheckboxGroup, Switch, RadioGroup, Select, ComboBox, SegmentedControl |
| 2. Collections | Menu, List, Tabs, Tree, Table |
| 3. Overlays and status | Dialog and Sheet, Popover, Tooltip, Banner, Badge, Progress |

- ComboBox is the base of the principal and object pickers (spec 7.5). Each option can show an avatar or a glyph before its name.
- The rich text editor, charts, comment thread and timeline (spec 7.5) are built with the apps that need them, on these components.

**A token for control outlines (spec 9.7).**

- `controlBorder` is the outline of a control whose outline is its only boundary: a text field, a checkbox, a radio button, the off state of a switch.
- The build checks it at 3:1 against the tile and the workspace, as WCAG 1.4.11 asks. Decision 0012 left this token for the component library.
- The values are Fjord #687C8A, Paper #85735C and Night shift #7A818C.
- The build now also checks danger text on the workspace, where a field's error can appear.

**Control height.**

- A control is as tall as a button: 2.2 times the small text size with a pointer.
- Where the pointer is a finger, it is 44 px, Apple's minimum touch target.
- Every control reads this one value (`--ui-control` in `packages/ui/src/controls.css`). It is layout, so it is not a theme token.

**How the controls look.** The look follows the Appearance mockup.

- **Fields:** each has its label above it, in small bold text, and its help and error below. A text field shows the accent ring whenever it has focus, because that is where typing goes. Other controls show the ring only for keyboard focus.
- **Choice controls:** checkboxes and radio buttons fill with the accent. A switch's track fills with the accent when it is on.
- **Segmented control:** a pill whose chosen option is filled with ink and labelled in the tile colour. The bar's selected-control tokens are not used, because Fjord's are white for the navy bar and would not show on a white tile.
- **Select and ComboBox:** they open a list under the field, at least as wide as it. The chosen option is in bold, with a check in the accent.

**Option names.** An option with a second line (a person's role, a severity's meaning) has that line in its name, after a comma that only assistive technology hears: "High, A feature is broken". This keeps all of an option's visible text in its name (WCAG 2.5.3, label in name). Typing to jump still matches the first line alone.

**Avatar initials.** The initials are drawn by CSS from a data attribute, and are not text in the page.

- An avatar is named by its label, so its initials are a picture of the person.
- As text, they were counted as visible text of any option or button that held the avatar, and broke label in name.
- The screenshots were checked before and after the change, and the pixels are the same.

**Testing open popovers.** A story with the parameter `overlay: true` is checked with axe and photographed as the whole page. Popovers render at the end of the page, outside the story.

**Batch 2: collections.** Menu, List, Tabs, Tree and Table are built on React Aria Components.

- **Menu shortcuts.** A menu item can show a keyboard shortcut, written as React Aria writes keys ("Meta+Shift+D") and shown as macOS shows it ("⇧⌘D"). The shortcut is drawn by CSS, as the avatar initials are, and is read once through React Aria's `Keyboard` slot. React Aria passes no `aria-keyshortcuts` to a menu item, so the slot is the only way the shortcut reaches assistive technology. A shortcut with an unknown or repeated modifier, or no key, is an error, so a typo fails in the stories instead of showing something wrong.
- **Selection in a list.** With single selection, the arrow keys move the selection, as in Mail's message list. With multiple selection, each row has a checkbox and the arrow keys only move focus.
- **Row names.** A row's name is all of its visible text, joined with commas: sender, subject and time. This keeps label in name (WCAG 2.5.3), as for options in batch 1. A tree item is named the same way: "Inbox, 12".
- **Long collections.** A list or table can be virtualized (spec 9.4). Only the rows on screen are in the page, and Home and End reach the first and last rows. React Aria's virtualizer draws every row when `NODE_ENV` is `test`. The story tests set `process.env.VIRT_ON` so that they test what ships.
- **Table.** Columns can be aligned to the end, for numbers, and sorted, with an arrow on the sorted column. A selection column appears only for multiple selection. Column resizing is left for the first app that needs it (Bugs, Phase 1), so that it is built against real use.
- **Names.** The table's parts are `TableHeader`, `TableColumn`, `TableBody`, `TableRow` and `TableCell`. `Column` is already the shell's column (decision 0020).
- **Buttons inside items.** A `<button>` does not inherit the text size, so the tree's chevron and the input buttons set `font: inherit`. Their sizes are in em of the text around them.

**Changes to the test harness and the token check.**

- A story with `surface: "tile"` is shown on a tile, where these components live in the apps.
- The screenshot waits until the page has not changed for three frames, up to two seconds, instead of a fixed wait. Virtualized rows and popovers settle at different speeds.
- The token check now allows `calc(token * -1)`, box-shadow lengths in px (they are layout, like borders), and React Aria's `--tree-item-level`, which is a count.
- Two fixes for intermittent failures: the bundled fonts are asked for again, up to ten times, before the setup reports them missing; and the shell column returns focus to its title after the navigator panel has gone, not in the next frame, because the panel's focus scope took focus back while it was still there.
- The story tests run at most four browser pages at once, as many as CI's runner has CPUs. On a 14-CPU Mac, one page per CPU filled the test container's 8 GB, and the out-of-memory killer stopped a run.
- A virtualized list keeps its padding on a frame around the scroller, not on the scroller. React Aria's virtualizer lays rows out from the scroller's edges and does not see CSS padding. After the story was resized to iPhone width, a row was sometimes as wide as the padded box, so the list scrolled sideways, or Home left it scrolled by the padding. Both showed as intermittent screenshot failures.
- The test container runs as linux/amd64 everywhere, under emulation on an Apple silicon Mac. CI's runner is x86-64, and WebKit there blends colours very slightly differently from arm64: every baseline drawn on the Mac differed from CI's, mostly within the comparison's threshold, but one anti-aliased pixel on an icon did not. The baselines are now drawn as amd64.
- A story may take 60 seconds, not Vitest's default 15. After its interactions it takes six or more screenshots, each with an axe check, and on CI's runner two stories passed 15 seconds.

**Batch 3: overlays and status.** Dialog and Sheet, Popover, Tooltip, Banner, Badge and Progress.

- **Dialog and Sheet are two components.** They follow Apple's split between alerts and sheets.
  - A `Dialog` asks one question ("Delete #platform-dev?"). It is an alert dialog, named by its question and described by its text. It is not closed by a press outside, because an answer is expected. Escape cancels.
  - A `Sheet` holds a task or settings, like Appearance. It has a title and a close button, and its body scrolls. A press outside closes it, unless the sheet holds input that would be lost.
  - On a screen narrower than 600 px, a sheet rises from the bottom edge across the whole width, above the home indicator, as sheets do on iPhone.
  - Both dim the app with a new token, `scrim`, and return focus to the control that opened them.
- **Motion.** Dialogs and sheets fade and rise in 160 to 240 ms, easing out like a spring settling (spec 9.2). With reduced motion, only the fade is left. An indeterminate progress bar slides; with reduced motion it pulses in place instead. The spinner keeps turning, because it is small and it is the only sign that something is happening.
- **Popover** is a dialog by its control: focus moves in, stays there with Tab, and goes back to the control on Escape or a press outside. Commands belong in a Menu, not a Popover.
- **Tooltip** is shown on hover and keyboard focus, as on macOS. Touch has no hover, so a tooltip never holds what someone needs: an icon-only button names itself with `aria-label`, and the tooltip shows that name, read as the button's description.
- **Banner tones** are info, outside, success and danger. Each tone's text, icon and close button use the tone's text colour, which the build checks against its fill. Info sits on the chip, not the soft accent, because in Paper the soft accent is almost the danger fill. A banner that appears while someone works can be `live`. Danger is then an alert and the others a status.
- **Badge tones** are neutral, info, accent (a count that asks for attention), outside, success and danger, as the mockups use them. Info ("In progress") has its own fill, `info`. It first used the soft accent, but in Paper that is terracotta, close to the danger fill of "High" (Aaron).
- **Progress** is a bar, with a percentage or a value in words ("3 of 12 mailboxes"), or with no known end. A `Spinner` is for a short wait in place. Neither announces each change.
- **One floating surface.** Menus, the lists of Select and ComboBox, popovers and tooltips share one stylesheet (`overlay/floating.css`). Before, menus and option lists each had their own copy of the same declarations.

**Tokens.**

- `scrim`, per theme: Fjord rgba(14,34,51,0.36), Paper rgba(42,33,24,0.32), Night shift rgba(0,0,0,0.6). It only dims, so it is not contrast-checked.
- `info`, per theme: the fill for work in hand, with ink text. Fjord #DDF1F0 and Night shift #2B3414, their soft accents as before; Paper #DDE6EC, a dusty blue.
- Two new pairs: ink on info at 4.5:1, and the accent on the chip at 3:1, for a progress bar's fill on its track.

**One new dependency.** `@react-types/shared` (Apache-2.0, from the React Aria project, already installed with it). Our public props extend its types, so the package's type declarations must be able to name them.

## Why

- **The list:** these are the controls every mockup uses: the Appearance sheet's radio cards, segmented controls and switch; the search fields; the mail, channel and file lists; the bug table; the outside-sender banner. With them, Phase 1's apps start from finished parts.
- **controlBorder:** the existing `border` token is a soft divider. It would make a text field's edge almost invisible, which WCAG 1.4.11 does not allow for a control's only boundary.
- **44 px on touch:** the iPhone and iPad apps share these components. Apple's guidance is 44 points, and the pointer media query sets it without the component knowing the device.

**Tests.** Batch 1 has 75 stories, batches 1 and 2 together have 95, and all three batches have 116. They run in WebKit, with axe and screenshots in every theme and size class. The interactions cover:

- typing, live validation and errors read with the field;
- a search's Enter, Escape and clear button;
- checkbox, switch and radio by pointer and keyboard, including the indeterminate state;
- a segmented control that always keeps one choice;
- choosing from a Select by pointer and by keyboard, with focus returning to the field;
- a ComboBox narrowing as the person types;
- in batch 3: a dialog answered, cancelled with Escape and not closed by a press outside; a sheet closed by its button, Escape and a press outside, with focus back on its opener each time, and a task sheet that keeps typed input when pressed outside; a popover's focus kept inside and returned; a tooltip on hover and on keyboard focus, hidden by Escape; live banners as status and alert; progress values read as text.

Two problems were found and fixed while batch 1 was built:

- **A race in the keyboard test.** The Select test once typed before React Aria had moved focus into the open list. The test now waits for focus to reach the list. It then passed five runs in a row.
- **Visual faults found by viewing the screenshots.** WebKit drew its own clear button beside ours in the search field, and the combo box's list was anchored to the text input instead of the whole field. Both are fixed.

## Consequences

- Spec 9.2 lists the components, and spec 9.7 lists the new token and pairs.
- **iOS:** Safari zooms into a text field whose text is smaller than 16 px when it gets focus. The iOS app must stop this zoom with its viewport settings when it moves onto these components, because fields use the 13 px control text.
- **Density** (comfortable and compact, spec 9.7) arrives with the Appearance settings. It will change `--ui-control` and the gaps, not each component.
- The app bar keeps its own Focus/Split switch, because it uses the bar's colours. It is not a SegmentedControl on a tile.
