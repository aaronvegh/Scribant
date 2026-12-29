# 0014: Bundled theme fonts, and no high-contrast theme yet

- **Date:** 2026-11-13
- **Status:** Accepted (Aaron, 2026-11-13). A fifth font, Chicago Kare under the MIT licence, was added by [0105](0105-five-themes-light-and-dark.md).
- **Spec sections:** 9.2, 9.7

## Question

1. The themes in spec 9.7 use Space Grotesk, Newsreader, JetBrains Mono and Inter. The content security policy forbids loading fonts from a remote host, so the app must ship the font files. They are licensed under the SIL Open Font License 1.1 (OFL-1.1), which is not on the allowed list in `deny.toml`. May we ship them?
2. Spec 9.2 mentions a high-contrast theme in two places, but 9.7 defines only Fjord, Paper and Night shift. Is a fourth theme part of Phase 0?

## Decision

1. **Yes. The four fonts ship inside the app under OFL-1.1.**
   - OFL-1.1 allows fonts to be bundled with software of any licence, including AGPL-3.0-or-later. The fonts keep their own licence; it does not apply to Coldline's code.
   - The font files go in with their licence text, as OFL-1.1 requires, and the app's acknowledgements list them.
   - The allowance covers fonts only. `deny.toml` checks Rust crates, so it does not change. Any other OFL-licensed dependency still needs Aaron's agreement.
2. **No high-contrast theme for now.** Aaron plans more themes later, and a high-contrast theme is considered with them. Spec 9.2 no longer lists one among the Storybook examples or the accessibility commitments. Every theme still has to pass the WCAG AA contrast check (decision 0012).

## Consequences

- When the component work starts, the font files are added with their licences, from the fonts' upstream releases.
- The accessibility list in 9.2 gets a high-contrast theme back when the later theme work adds one.
