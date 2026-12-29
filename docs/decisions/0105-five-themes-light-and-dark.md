# 0105: Five themes, each with a light and a dark mode, and fonts of their own

- **Date:** 2026-11-22
- **Status:** Decided. Aaron asked for the change and chose the design questions marked with his name; he left the technical choices to Claude.
- **Spec sections:** 9.7, 9.2
- **Changes:** [0046](0046-appearance-settings.md) (pairing a light and a dark theme), [0012](0012-theme-contrast-check.md) (body text is Inter), [0014](0014-fonts-and-high-contrast.md) (the bundled fonts), [0019](0019-component-library-foundation.md) (a screenshot in every theme).

## Question

Spec 9.7 had three themes: Fjord and Paper, which were light, and Night shift, which was dark. Following the system meant pairing one of the light themes with the dark one. Aaron asked that:

- every theme have a light and a dark mode, with Night shift renamed to something like Plasma and given a light mode;
- two themes be added, one that looks like the Mac today and one that looks like the classic Mac.

That raised these questions:

1. How does someone choose between a theme's modes?
2. Which classic Mac?
3. The spec said body text is Inter in every theme. May the Mac theme use the system font?
4. Which font draws the classic theme's headings, and may we ship it?
5. How do the story tests cover ten modes?

## Decision

### A theme and a mode (Aaron)

Appearance settings hold a theme and a mode: Auto, Light or Dark, as on a Mac. Auto shows the theme's light mode while the system is light and its dark mode while it is dark. A light mode of one theme can no longer be paired with the dark mode of another.

- The settings show the five themes as one row of cards. Each card pictures its theme in the mode on screen.
- Under the cards are the mode, the density and the accent.
- Until someone chooses, the theme is Fjord and the mode is Auto.

### The five themes

| Theme | Light mode | Dark mode | Headings | Body text | Own accent |
| --- | --- | --- | --- | --- | --- |
| Fjord | As before | New: navy throughout, a brighter teal | Space Grotesk | Inter | Teal |
| Paper | As before | New: warm brown-black, a lighter terracotta, the yellow highlight kept as a dark ochre | Newsreader | Newsreader | Terracotta |
| Plasma | New: white tiles on pale grey, with the black bar and its lime kept; lime as text is a dark olive | Night shift, unchanged | JetBrains Mono | Inter | Lime |
| Mac | New: the system's light greys and its blue | New: the system's dark greys | The system font | The system font | Blue |
| Classic | New: System 7 | New, and ours: white on black | Chicago Kare | Geneva, else Inter | Violet |

- **Plasma** is Aaron's name for Night shift.
- **Mac** and **Classic** are Claude's names, and are easy to change: they are one string each.
- **Classic is System 7** (Aaron), not Mac OS 8 or 9. Tokens can set colours, fonts, corners, borders and shadows, which is what System 7 is made of: white windows with black one-pixel outlines, square corners, hard black shadows and a grey desktop. The bevels of Mac OS 8 need more than tokens.
  - Its colours keep to the 216-colour palette of the time, such as `#CCCCFF` for the lavender and `#333399` for the accent.
  - No Mac of the time had a dark mode, so its dark mode is an invention.
- **Mac's colours are Apple's, moved as far as text needs.** The system blue `#007AFF` is 4.0:1 with white, below the 4.5:1 that text needs, so the accent is `#0066CC`. In the dark mode a bright blue carries dark text, since one accent token serves as both a button's fill and a link's colour.

### A theme chooses its fonts (Aaron)

The rule that body text is Inter in every theme is gone. A theme sets its heading font and its body font.

- Paper reads in Newsreader. Mac uses the system font throughout. Classic reads in Geneva where the system has it, as a Mac does, and in Inter elsewhere. Fjord and Plasma keep Inter.
- The sizes of body text and its strong weight stay shared tokens, so the reading size is the person's own in every theme.
- **The build's check changes.** It no longer checks that body text is Inter. It checks that each font list ends in a generic family, such as `sans-serif`, so text shows where a named font is missing.

### Chicago Kare is bundled, under the MIT licence (Aaron)

Classic's headings are in Chicago Kare, by Duane King: an outline font traced from Apple's bitmap Chicago.

- **Source:** `github.com/KingDuane/Chicago-Kare`, at commit `dca7a9e`. Its `LICENSE` file is the MIT licence, and is shipped beside the font.
- **Its Apple logo is left out.** The font has Apple's logo at U+F8FF. Our copy is a subset without it. The MIT licence allows the change.
- **What is not certain:**
  - The font's own metadata names the SIL Open Font License, not MIT. Both allow bundling. We follow the repository's licence file.
  - The font is a trace of Apple's design, as every Chicago lookalike is.
- It has one weight and no italic, and lacks twelve Latin-1 characters, among them ½, Ð and þ, which fall back to the system font.
- **Other fonts looked at:** Sysfont (its author's site is gone, and it lacks `# % < > ^ | ~`), ChiKareGo2 (Creative Commons Attribution, version not stated) and ChicagoFLF (called public domain, but its file says all rights reserved).

### In the tokens, each mode is a theme

- `ThemeFamily` is a theme as a person chooses it: an id, a name, its own accent, and a `light` and a `dark` `Theme`.
- `Theme` is one mode, as before. Its id is the theme's id and the scheme, such as `fjord-dark`, and that is what `data-theme` holds. The stylesheet, the contrast check and every component are unchanged.
- A theme states its fonts and shape once, and its colours and shadow for each mode. A test checks that the two modes share fonts, shape, accent and compact gap.
- Every accent is tuned for both modes of every theme. The build checks all fifty pairings, and all pass.

### The setting, and settings saved before this

The core's `AppearanceView` is now `theme`, `mode`, `density` and `accent`. A settings file written before this change is read as what it showed:

| The old file | Becomes |
| --- | --- |
| Following the system | The theme it showed by day, in Auto |
| One theme: Fjord or Paper | That theme, in Light |
| One theme: Night shift | Plasma, in Dark |

Someone who paired Paper by day with Night shift by night now has Paper in Auto, so their nights are Paper's dark mode. The web view's cached copy of the old shape is ignored, as 0046 says of any copy it cannot read, so the first launch after the update may paint its first frame in the default theme.

### Story tests: axe in ten modes, a screenshot in five (Aaron)

Every story is still shown in every mode of every theme, and axe checks each.

- **A story is photographed once for each theme**, in the mode the theme is known by: dark for Plasma, light for the others.
- **A story that shows the whole look is photographed in all ten.** It sets the parameter `everyMode: true`. The shell, the Appearance settings and the app mockups do.
- Photographing every story in all ten modes would take the baselines from 2,136 images to about 7,100, and the story job to more than three times as long. A theme's two modes share fonts and shape and differ only in colour, which axe and the token build check.

## Why

- **A theme and a mode** is what a Mac's own settings do, and five cards are easier to choose from than ten.
- **Fonts belong to the theme** because a Mac theme in Inter does not look like a Mac, and Aaron found "Inter throughout" too rigid.
- **Each mode as a `Theme`** kept the stylesheet, the check and the components as they were. Only the settings needed to learn about modes.

## Consequences

- A team's own theme (spec 9.7) will need both modes, and a tuning of every accent for each.
- Components were laid out with Inter in mind. Paper in Newsreader and Mac in the system font change text widths; the new baselines show where.
- The Mac theme's screenshots are taken on Linux, which has no San Francisco. They check layout, not the look on a Mac.
- `docs/design/mockups/appearance-settings.png` shows the old settings.
- Spec 9.7 changes in the same change as this record.
