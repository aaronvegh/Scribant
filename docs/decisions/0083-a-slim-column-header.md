# 0083: A slim column header

- **Date:** 2026-11-19
- **Status:** Decided by Aaron, after seeing renderings of each choice.
- **Spec sections:** 9.6

## Question

Each workspace column had a two-line header, about 80 pt tall: the app's glyph, its name in capitals, and the title of what it shows, with a close button. The workspace also kept a band of padding above the columns. In Focus, with one column, that height duplicated the tab bar, which already names the app. Aaron asked whether the header was needed at all.

The Focus mockups show no header. The Split mockups do, and there it tells columns apart, shows which has focus, and closes one. In a narrow column, its title is how the app's navigation opens (9.6).

## Decision

- **Every column keeps a header, as one slim line, about 36 pt.** It holds the app's glyph, the app's name, the title of what the column shows, where it came from, and the close button. Focus has the header too, so the column always looks the same and always has its close button. Aaron chose this after seeing renderings of the header removed in Focus.
- The app's name is in sentence case, muted, beside the title. It is no longer uppercase on a line of its own.
- In a column narrower than about 900 px, the title still opens the navigator ("#platform-dev ▾").
- The workspace's padding above the columns is reduced, so the tiles sit closer to the app bar.

## Consequences

- `packages/ui/src/shell/Column.tsx` and `column.css` draw the header on one line, and `shell.css` reduces the workspace's top padding.
- The baselines of every story with a column change. The column stories check the header's title and close button.
- Spec 9.6 records it.
