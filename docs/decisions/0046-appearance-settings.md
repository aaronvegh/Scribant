# 0046: Appearance settings, kept on the device

- **Date:** 2026-11-15
- **Status:** Decided. Aaron chose the two design questions; he left the technical choices to Claude. Where the settings open was changed by [0047](0047-menu-bar-and-settings-window.md): in the Settings window, not a sheet. Pairing a light theme with a dark one, and its Light and Dark badges, were replaced by [0105](0105-five-themes-light-and-dark.md): every theme has both modes, and the setting is a theme and a mode.
- **Spec sections:** 9.7, 9.2

## Question

Phase 1 step 12 asks for "the appearance settings: theme, density, light and dark pairing". Spec 9.7 lists "theme, density (comfortable or compact), accent override, and following the system's light or dark setting by pairing a light and a dark theme". The mockup `docs/design/mockups/appearance-settings.png` shows the sheet. The spec does not say:

- how the cards behave while following the system, when two themes are in use at once;
- which accents can replace a theme's own, and how each one still meets the contrast rules;
- what compact density changes;
- where the setting is kept, and what it belongs to;
- what someone sees before choosing anything.

## Decision

### Following the system: three cards, badged Light or Dark (Aaron)

The settings always show the three theme cards, as in the mockup.

- **When following the system is off:** the cards are one choice, the theme.
- **When it is on:** each card has a Light or Dark badge, and the cards become two choices. The light theme is chosen from Fjord and Paper, and Night shift is the dark theme.
  - Each choice is its own radio group, named for assistive technology "Theme while the system is light" or "Theme while the system is dark". Both groups share one row on screen.
- **Turning following on or off keeps the theme on screen:**
  - Turning it on puts the theme on screen in its scheme's place.
  - Turning it off makes the theme on screen the only theme.

Each theme has a `scheme`, `light` or `dark`. A theme of the wrong scheme for its place, or one this build does not know, falls back:

- when following the system, to the first theme of the scheme wanted;
- otherwise, to the default theme.

### The mockup's five accents, each tuned per theme (Aaron)

The accent swatches are terracotta, teal, blue, violet and lime. Each one is the accent of a built-in theme or close to it.

- Each theme states its own accent. Choosing that accent means no override, so the setting holds `null`. When the theme changes, the new theme's own accent then applies.
- **Each theme also has each other accent tuned for it.** For example, lime as text on Paper's cream is a darker olive (`#4A5E00`), and violet on Night shift is a light lavender (`#BBA2FF`).
  - An accent sets the accent, the text on it, the soft accent, the highlight line and the bar accent.
  - On Fjord and Night shift it also sets the highlight and info fills, which are tints of the accent there. Paper keeps its yellow highlight.
  - On Night shift it also sets the selected control, which is the accent there.
- **The token build now checks every theme with every accent** against the same rules (decision 0012), and fails on any miss. All fifteen pass. The token tests check each pairing too.
- The stylesheet writes each other accent as `[data-theme="<theme>"][data-accent="<accent>"]`, which holds only the tokens it changes.

### Compact density tightens the gap

Each theme has a `compactGap`:

| Theme | Comfortable gap | Compact gap |
| --- | --- | --- |
| Fjord | 10 px | 7 px |
| Paper | 14 px | 10 px |
| Night shift | 8 px | 6 px |

The stylesheet writes it as `[data-theme="<theme>"][data-density="compact"]`.

Components already space themselves in multiples of `--cl-gap`, so the whole UI tightens without changes to any component. Type sizes do not change: Dynamic Type and the reading size stay the person's own (spec 9.2).

### Three attributes on the root

The app sets `data-theme`, `data-accent` (only when overriding) and `data-density` (only when compact) on the document's root.

- Every token block answers to these attributes on the same element.
- This lets a card's preview or a swatch picture any theme with any accent: it sets the same attributes on itself and reads the tokens like any component, with no colour in code.

### Kept by the client core, for the device

The setting belongs to the device, not to an org. One person's Mac looks the same whichever org is open, and an org's server never learns how someone's screen looks.

- **Storage.** The client core keeps the setting in `appearance.json` in its data folder, beside the accounts. The file is written beside the old one and renamed over it, so a crash leaves either the old setting or the new one.
- **Commands.** The core exposes `appearance` and `setAppearance`. A change raises a `Change` of kind `appearance`, which names no account.
- **Checks.** The core does not know the themes, which live in `@coldline/tokens`. It checks only that each id has the form a theme or accent id takes: lower-case letters, digits and hyphens, starting with a letter, and at most 64 characters. An id of that form is also safe in an attribute selector.
- **A file that is not valid** is read as the defaults and logged, and the next change replaces it. Looking different is better than not starting.
- **First paint.** The web view keeps a copy of the last setting it applied in `localStorage` and applies it before the first paint. A launch therefore does not flash the default theme before the core answers.
  - Nothing private is in the copy.
  - A copy that is not of the right shape is ignored.

### The defaults follow the system

Until someone chooses, Coldline uses:

- Fjord by day and Night shift by night, following the system's setting as an Apple app does;
- comfortable density;
- each theme's own accent.

### The settings

`AppearanceSettings` is in `@coldline/ui`, built as in the mockup:

- the theme cards, each with its preview drawn in its own theme and the chosen accent, and its name in the theme's heading font;
- the density and following-the-system rows, as segmented controls;
- the accents, as a horizontal radio group of swatches drawn in the theme on screen. The swatch of the theme's own accent is named "…, the theme's own" for assistive technology.

Where only one card fits across, as on an iPhone, each card puts its preview beside its text.

The mockup's last line, that teams can publish their own themes, is left out until they can.

The mockup shows them in a sheet. They are shown in the Settings window instead, which Coldline ▸ Settings… (⌘,) opens ([0047](0047-menu-bar-and-settings-window.md)). Every string is in Fluent (decision 0045).

## Consequences

- Adding an accent means tuning it for every theme. The build refuses one that misses a rule.
- A team theme (spec 9.7) will need a `scheme`, its own accent and a tuning of every other accent. If it gives none, a person cannot override its accent.
- An org default that admins can lock, which spec 9.7 lists as proposed, would sit above this device setting when it comes.
