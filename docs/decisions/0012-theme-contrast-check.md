# 0012: The theme contrast check and token build

- **Date:** 2026-11-13
- **Status:** Accepted (2026-11-13). Aaron left the technical choices to Claude. The check that body text is Inter was replaced by [0105](0105-five-themes-light-and-dark.md): a theme chooses its fonts, and each font list must end in a generic family.
- **Spec sections:** 9.7

## Question

The Phase 0 design-system task is "tokens and the three themes, with the contrast check". Spec 9.7 says every theme meets WCAG AA, "4.5:1 for body text, 3:1 for large text and controls", and that "the build checks each text and background token pair and fails a theme that misses". The spec leaves these questions open:

1. Which token pairs are text on a background, and which are controls?
2. Are the dividing lines (border, separator, bar line) checked?
3. What should change when a built-in theme misses?
4. Which other rules of 9.7 can the build check?
5. How do the tokens reach CSS and components?

## Decision

1. **The pairs** (`packages/tokens/src/check.ts`, `PAIRS`):
   - Each text token (ink, muted, faint) on each surface it can sit on: workspace, tile, chip, accent soft and highlight. All are 4.5:1, because any text token can label anything.
   - Accent as text (links, accent labels) on tile, chip and accent soft, at 4.5:1. Accent text directly on the workspace is not allowed.
   - Each fill with its own text, at 4.5:1: bar text and bar muted text on the bar, the selected control, text on accent, and the three status fills.
   - Status text on a tile too, at 4.5:1, where it appears without its fill.
   - Controls, at 3:1: accent on tile and on workspace (buttons, checkboxes, the focus ring); the selected control on the bar; the highlight line on the highlight and on a tile.
   - Large text is checked at 4.5:1 like other text, because the text tokens are shared by every size.
2. **The dividing lines are not checked.** Border, separator and bar line divide areas that already differ by colour or spacing. WCAG 1.4.11 does not ask such dividers to contrast, and at 3:1 they would change the look of all three themes. A control whose outline is its only boundary, such as a text field, needs its own token. That token arrives with the component library, and is checked at 3:1.
3. **Three values change, each as little as it can.** All were text pairs below 4.5:1:
   - Fjord faint: `#5E7383` → `#506474`. It was 3.77:1 on the workspace and 4.40:1 on a chip.
   - Fjord accent and highlight line: `#00807F` → `#007574`. Accent text on accent soft was 4.08:1.
   - Night shift faint: `#9096A0` → `#989EA8`. It was 4.40:1 on accent soft and on the highlight.

   Paper passed unchanged. Night shift's bar muted text keeps `#9096A0`, which is 6.62:1 on its bar.
4. **The build also checks:**
   - that every colour token is a colour it can read (`#RRGGBB`, `rgb()` or `rgba()`);
   - that "outside" fill and text are amber: hue 20° to 50°, saturation at least 0.3;
   - that body text is Inter.

   Fixed app glyph colours and the Apple behaviours are not tokens, so they are not checked here.
5. **CSS and TypeScript.**
   - `pnpm --filter @coldline/tokens build` checks every built-in theme, then writes `dist/themes.css`.
   - In that file, each theme is a block of `--cl-*` custom properties under `[data-theme="<id>"]`. Fjord, the default, is also under `:root`.
   - Components read `cssVar.ink` and so on, which are `var(--cl-ink)`. The client changes theme by setting one attribute.
   - Each theme gains an `id` (`fjord`, `paper`, `night-shift`).
   - The build refuses an id or value that could break out of its CSS rule. A team's own theme (spec 9.7) therefore goes through the same check and the same writer.
   - Node 22.18 or later runs the TypeScript directly, so the package needs no bundler. Its only new dependency is `@types/node` (MIT), for development.

## Why

- **Every text token on every surface.** This is the literal reading of "each text and background token pair". It is also what a component author can rely on without looking anything up.
- **The dividing lines.** Checking them would hold decorative lines to the standard for controls, which WCAG itself does not do.
- **The smallest changes.** The mockups stay recognisable, and each change is to a token, never a component, as spec 9.7 and CLAUDE.md require.

## Consequences

- **The component library** adds a control-border token for outlined fields, checked at 3:1.
- **CI** runs the token tests and the build in the TypeScript job.
- **Spec changes** in the same change as this record: 9.7 and section 12.
