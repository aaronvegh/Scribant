# 0155: Large text in the stories, and the audit on the simulator

- **Date:** 2026-12-03
- **Status:** Decided. Claude chose the checks and the fixes, which Aaron delegates.
- **Spec sections:** 9.4, 9.2, 9.7
- **Plan:** phase-3-plan.md, step 14
- **Builds on:** [0016](0016-visual-regression.md), [0132](0132-the-touch-idiom.md), [0126](0126-the-ios-shell-plugin.md)

## Question

Spec 9.4 promises text scaling up to 200%, and step 14 asks for Dynamic Type at 200% in the stories. Under touch the root's size follows Dynamic Type (0132), so a page that is right at 17 px can still break at 34 px. How is that checked, and what does the check count as broken?

## Decision

**Every story is checked once more at Dynamic Type's 200%.** After its themes and sizes, a story that has a touch size is drawn again:

- on its narrowest touch size, in the default theme, with the root at 34 px, twice iOS's Body;
- photographed, as `<theme>-<size>-200`, before the checks, so that a failure can be seen;
- checked with axe, as every story is;
- checked for reflow (WCAG 1.4.10): **the page must not scroll sideways.** What scrolls within itself, as a code block or the filters do, may. A failure names the innermost elements that reach past the page's edge.

**Titles scale with the text under touch.** `--cl-title-size` was a fixed size. Under touch it is now the theme's title size in rem, against iOS's 17 pt Body, so it grows with Dynamic Type as the body sizes do.

**What iOS never draws is not checked at 200%.** A story says `largeText: false` for that. These stories draw the page's own shell, its app bar and columns:

- the shell's, the app bar's and the page's tab bar's stories;
- the older mockups drawn in `MockWindow`.

On iOS the system's shell takes their place (0126). Its stories and the iOS mockups are checked. One more story is left out: two people's editors side by side, which shows them working together and is not a screen. Each editor alone is checked.

**What the check found, and how it was fixed.** Each fix is in the component's stylesheet, under touch where the Mac should not change, with tokens only:

- **Words wrap rather than run off the screen.** This applies to buttons, segments of a segmented control, menu items and a select's options, badges, a banner's long address, a recipient's address, a mail's delivery notes, the kind and size of a file, and a document's path.
- **Rows wrap their parts onto a second line.** This applies to a mail row's time under its sender, a thread's last reply, a file's Try Again under its name, a message held back with its Try Again, the file list's tools, a document's header, the groups of a formatting bar, and Send under a mail's tools.
- **A card puts its picture above its words** where the words would be left a narrow strip. This applies to the theme cards in Appearance.
- **Home's cards and lists** go one to a row when two would not fit.
- **A submenu under touch opens below its item**, over the menu, as iOS's do. There is no room beside it on a phone.
- **Nothing that floats is wider than the screen.** This applies to menus, popovers, a select's list and the org switcher. The comments panel is never wider than where it is.
- **Tabs scroll sideways within their row** under touch, as the filters do.
- **A month's days share the width** of the date picker, square, rather than keeping a fixed size.
- **A code block in a message** stays a block that scrolls within itself. "Edited" follows only a last paragraph on its line. Before, a code block that ended a message was drawn inline and ran past the message's edge.
- **What scrolls takes focus.** A message's code block, and a mail's reader and preview, are focusable, with a focus ring, so a keyboard can scroll them (WCAG 2.1.1). The reader is a group named by the subject.
- **Story frames** that stood for an app's column now let it shrink, as the app's columns do. Before, they grew with their content.

**Xcode's accessibility audit runs on every screen of the simulator test.** Each screen the test photographs is audited first: what VoiceOver reads, hit regions, contrast, clipped text and Dynamic Type. Every issue is written to the log. An issue fails the test unless it is one of these, each named in the log:

- a hit region on text, which is not a control;
- a field whose label is "clipped": the label is not drawn, what is typed is;
- a title the system's bar shortens, which VoiceOver reads whole;
- the system's own controls: the search field's clear button and the photo picker's views;
- text the audit cannot tie to an element, which is text behind a menu or a sheet, hidden from VoiceOver as it should be. The VoiceOver pass on a device checks this.

**What the audit found and was fixed.** A mail row's swipe buttons on the side not uncovered had no width but were still there for VoiceOver. Only the side a row uncovers is there now.

## Why

- **A check that runs on every story** finds what a person with large text would find, screen by screen. It keeps finding it as the screens change. A pass by hand finds it once.
- **The narrowest touch size** is where large text breaks first. A wider one adds time and finds little more.
- **Reflow is what large text breaks.** Contrast and names do not change with the size. Reflow does. Axe runs again because a size can change what is hidden or shown.

## Consequences

- `screenshots.ts` runs the pass, with `largeText: false` to leave a story out. There is a `*-200` baseline for each story checked, reviewed in the diff like any other.
- The token tests check `--cl-touch-title-size` for each theme, and that touch takes it.
- `EnrolAndReturn.swift` audits each pictured screen, and `knownIssue` says why an issue is let pass.
- The VoiceOver pass on a device is the rest of step 14.
