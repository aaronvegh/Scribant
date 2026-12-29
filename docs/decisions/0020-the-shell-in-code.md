# 0020: The shell in code

- **Date:** 2026-11-13
- **Status:** Decided. Aaron left the technical choices to Claude; the look is reviewed at the design review.
- **Spec sections:** 9.6, 9.7

## Question

Spec 9.6 describes the shell: the app bar, Focus and Split, and the column title as navigator. Building it raised questions the spec leaves open:

- how the bar's order and the columns' order relate when tabs are dragged;
- where an app's glyph colour comes from;
- what assistive technology hears for each tab's state;
- how the shell's state is held.

## Decision

**State (`packages/ui/src/shell/model.ts`).**

- The shell's state is plain data, with a reducer that holds every rule. It is tested without React.
- The caller owns the state, through `useShellState` or its own store, so the app can keep and restore it later.
- The state holds:
  - the tabs in bar order;
  - the pinned apps;
  - the columns in opening order;
  - the focused app;
  - the mode (Focus or Split);
  - where each app was opened beside from.
- **Opening** an app adds its column at the end. "Open beside" adds it right after its source, and its tab right after the source's tab, if the tab was not already in the bar.
- **Closing** an app closes its column. Its tab stays, dimmed, if the app is pinned; otherwise the tab goes. Focus passes to the column that takes the closed one's place, or the one before it.
- **Dragging a tab** reorders the bar. If the app is open, its column moves too: as many open apps come before it in the columns as come before it in the bar. A tab dragged to the end gives the last column; dragged to the start, the first. Columns otherwise keep the order apps were opened (spec 9.6).

**Layout.**

- In Split, the number of columns on screen is floor(workspace width ÷ 440), at most 4.
- When fewer than 2 fit, Split shows the focused app alone, as Focus does. With 1440 px that is 3 columns, 1024 px gives 2, and below 880 px one.
- More columns scroll sideways, snapping a column at a time.
  - Focusing an app off screen scrolls the least needed to show it.
  - Scrolling the focused column off screen moves focus to the nearest column on screen, so the focused app is always visible.
- A column narrower than 900 px shows its title as a navigator: "#platform-dev ▾".
  - The title opens a panel over that column only. Focus stays inside the panel, and Escape or a choice closes it and returns focus to the title. A press outside closes it without moving focus.
  - Apps read their column's width through `useColumn()`, and show navigation as a pane when the column is wide.
- The iPhone always shows one app.
  - The bar sits at the bottom, below the safe area.
  - The current app's tab shows its name and hangs from the content with the accent strip at its bottom edge.
  - Other open apps show as glyphs, then **+** and the assistant button.
- On the Mac, the bar leaves room for the window controls, which macOS draws over it (Tauri's overlay title bar), and the bar is the window's drag region.

**The bar in a narrow window** (Aaron chose this).

- Nothing is ever cut off part-way. When the tabs do not fit at full width, they give way in a fixed order:
  1. Every tab whose app is not on screen shows only its glyph: pinned apps that are closed, and open apps scrolled out of view. They change together, as one group.
  2. Then every app on screen other than the focused one, also as one group.
  3. Then tabs move into a **»** menu, from the right: apps not on screen first, then apps on screen.
- So a tab that shows its name is always an app on screen. Changing the tabs one at a time, from the right, gave a bar where some names showed and some did not with no visible reason (Aaron's review).
- The focused app's tab always stays in the bar.
- A glyph-only tab keeps its name for assistive technology and shows it as a tooltip.
- A hidden copy of the tabs measures each one with and without its name. `fitTabs`, a pure function with its own tests, decides each tab's form.
- The Ask box keeps its width (17em). Only when the bar has no room left at all does it shrink, to no less than 9em, dropping the ⌘K hint before its label.
- The Mac window is at least 760 px wide (`tauri.conf.json`).
- An iPad window narrower than 600 px, in Slide Over or a narrow Split View, uses the iPhone layout, as iPadOS apps do in a compact size class.

**The bar's geometry** (from the mockups, checked by measuring the screenshots against them).

- The bar is 50 px tall with 13 px text. The tabs, +, », the wordmark and the controls at the end all start at the same top, 11 px down.
- The tabs run down to the bar's bottom line. The bar's line is drawn beneath them, so a joined tab covers it and meets the workspace with no edge.
- The controls (Focus/Split, Ask and the account) are 30 px tall and stand clear of the bottom line.
- The focused tab's strip runs along its top edge, as in the mockups, in a new token, `barAccent`, checked at 3:1 against the bar. Fjord's accent was 2.9:1 against its navy bar, so the strip merged with the bar and the focused tab looked shorter than its neighbours (Aaron's review). Fjord's bar accent is a brighter teal, #2EB8AA (6.7:1); Paper and Night shift already stand out, so their bar accent is their accent. A strip drawn inside the tab was tried and rejected.
- The focused column's ring is its accent border plus a box-shadow, 2 px in all (the shared `ring` token). A shadow follows the border radius exactly. The column scroller keeps a ring's width of room inside it: without it, the scroller clipped the ring's outer pixel along the edges but not at the corners, so the corners looked heavy and rough.

**Glyph colours (spec 9.7).**

- An app's glyph colour is the same in every theme. Each app, built in or the team's own, picks one of eight shared tokens: slate, teal, blue, violet, orange, pink, green and amber.
- The glyph or initials on them are white. The token build checks each colour at 4.5:1, so the same colours serve avatars, whose initials are text.
- A team's own app cannot set an arbitrary colour, so its glyph is always legible and always fits the themes.

**Tabs for assistive technology.**

- The tabs are a horizontal list of options, from React Aria's list box. That gives arrow-key movement, typeahead, and drag and drop that works from the keyboard as well as with a pointer.
- Each tab's state is part of its name: "Docs (column 2, focused)", "Mail (pinned)". React Aria uses the description for drag instructions.
- The column number is drawn with CSS, so it is not read twice.

**The rest of the bar.**

- **+** opens a menu of every app.
- The Focus/Split switch is a single-choice toggle group.
- The Ask box responds to ⌘K anywhere in the window and announces the shortcut with `aria-keyshortcuts`. Its label stays for screen readers when it shrinks.
- The account button names the person and the org.

**New components:**

- `AppGlyph`;
- `Avatar`, with initials, until profiles add photos;
- `AppBar`, `Column` and `Shell`.

Every value comes from tokens, and the stories cover:

- the app bar on Mac, iPad and iPhone;
- a column, wide and narrow, focused and opened beside another;
- the navigator panel;
- the shell in Focus, Split and Split with more columns than fit;
- the iPhone.

## Why

- **State as data:** the shell's rules are where it can go wrong (spec 9.6's column rule, what closing does to focus, how dragging moves columns), and a pure reducer tests them exactly.
- **Narrow windows:** tabs that are not on screen matter least, so they give way first. Whole groups change at once, so whether a tab shows its name always means the same thing. A glyph still identifies the app, because glyph colours are fixed. A menu is better than a row that scrolls or clips, because every app stays one press away and nothing looks broken.
- **The drag rule:** it is the one rule that satisfies all three of spec 9.6's statements at once: columns follow opening order, open beside goes to the right of its source, and dragging a tab reorders columns. It also gives the obvious result at both ends of the bar.
- **Tab names:** axe found two faults while this was built. An `aria-label` that did not contain the tab's visible column number broke WCAG 2.5.3 (label in name). The Ask box had no name at all when its label was hidden with `display: none`. Putting the state into the name in parentheses, and drawing the column number with CSS, fixed both. A screen reader hears the app first and its state after.
- **Glyph colours:** spec 9.7 fixes them across themes, and a fixed palette is the only way to promise contrast for colours a team chooses.

**Tests:**

- 20 unit tests cover the reducer, the column rule, the visible-column rule, the mapping from a drop to a move, and how tabs fit a narrow bar.
- 27 stories run their interactions in WebKit, with axe and screenshots in every theme and size class. The interactions cover:
  - switching apps in Focus;
  - switching to Split;
  - closing a column leaving a pinned tab;
  - focusing an off-screen column, which scrolls it on screen;
  - **+** opening an app at the end of the bar;
  - ⌘K;
  - a crowded bar, where the » menu opens a hidden app and every tab ends inside the row;
  - a compact iPad window switching to the iPhone layout;
  - the account button;
  - the navigator's focus handling;
  - the iPhone bar.
- Dragging tabs is covered by the reducer tests. Driving React Aria's drag and drop from a test is not reliable in WebKit, so the drag itself is checked by hand in Storybook.

## Consequences

- Spec 9.6 and 9.7 record the decisions above.
- **The app** keeps the shell's state in the client core with the rest of the account's settings when the shell replaces the skeleton UI. It sets Tauri's overlay title bar on the Mac.
- **The Ask box and the account menu** are callbacks here; they are built with the assistant (8.9) and the account switcher.
- **Baselines:** full-window shell screenshots are larger than component ones, about 60 KB each; the library's baselines total about 2.5 MB. Git LFS is the remedy if they grow large (decision 0016).
