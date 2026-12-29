# 0019: The component library's foundation

- **Date:** 2026-11-13
- **Status:** Decided. Aaron agreed the npm licences; he left the technical choices to Claude.
- **Spec sections:** 9.2, 9.7

## Question

How the component library is set up before its components are built (Phase 0, design system):

- how the theme fonts are bundled;
- which values beyond the theme tokens components need;
- how decision 0016's story tests run;
- how npm packages are held to the same licence list as Rust crates.

## Decision

**Fonts (decision 0014).**

- `packages/tokens/fonts/` holds the four fonts as variable WOFF2 files on the weight axis, in their Latin and Latin Extended subsets:
  - Inter and JetBrains Mono, upright and italic;
  - Newsreader, upright and italic;
  - Space Grotesk, which has no italic.
- The files come from the upstream releases as packaged by Fontsource 5.3.0. Each folder carries its `OFL.txt`.
- `fonts.css` declares them under the family names the tokens use (`'Inter'`, `'Space Grotesk'`, `'Newsreader'`, `'JetBrains Mono'`), with `font-display: block`. They load from the app itself, so text never flashes in a fallback font.
- `@coldline/tokens/fonts.css` exports the file.

**Shared tokens (spec 9.7).**

- Body text is Inter in every theme, so its sizes do not change with the theme either.
- Three tokens are the same in every theme and are written once on `:root`:
  - `bodySize` (15 px);
  - `smallSize` (13 px, for controls, labels and secondary text);
  - `strongWeight` (600).
- The values come from the mockups. They are reviewed with the rest of the design at the design review.
- Components reach them through `cssVar`, like the theme tokens.

**Only tokens in UI code.**

- `scripts/ui-tokens-only.mjs` runs in CI over `packages/ui` and the app's UI. It fails on:
  - any colour written out;
  - any colour, font, radius, padding, margin, gap or shadow property that is not a token, a `calc()` or `color-mix()` of tokens, a keyword, or an `em` multiple of the token-set text size.
- Layout values, such as widths and grid tracks, are not checked.

**Story tests (decision 0016).**

- `packages/ui` runs Storybook 10.6.7 with its Vitest addon and accessibility addon, Vitest 5.1.0 and Playwright 1.65.0 in WebKit.
- After each story renders and its interactions run, a test hook shows it in each size class and each theme. The size classes are iPhone (402 × 874), iPad (820 × 1180) and Mac (1440 × 900).
- In each of the nine combinations:
  - axe checks the story against WCAG 2.2 A and AA;
  - its screenshot is compared with the baseline in `__screenshots__` beside the story.
- axe runs in every theme, not only the default, because a component that pairs the wrong tokens can pass in one theme and fail in another.
- Each story renders in a frame padded by the theme's gap, so focus rings and shadows are not cut off.
- **Steady pixels:**
  - The fonts are loaded before the first story, and the run fails if any of the four is missing.
  - Animations and transitions are off.
  - `Date` is fixed.
  - pixelmatch compares with a colour threshold of 0.1, and no pixel may exceed it.
- **The test server** listens on 127.0.0.1 only. It may write screenshots; Storybook's plugin turns that off unless the configuration allows it. It may not run commands.
- **Where the tests run:**
  - The tests refuse to run outside Linux, so no one makes baselines on a Mac by mistake.
  - `pnpm test:visual` copies the working tree into `mcr.microsoft.com/playwright:v1.65.0-noble` and runs them there.
  - With `--update`, it writes new baselines back. On failure, it brings back the actual and diff images to `packages/ui/.vitest/attachments/`.
  - CI's Stories job runs the same command in the same image, and never updates baselines.
- **Telemetry:** Storybook's usage telemetry is off.

**npm licences.**

- `scripts/npm-licences.mjs` checks every npm package in the workspace, shipped or build-time, against the allow list in `deny.toml`. The licences job runs it beside `cargo deny`.
- Aaron agreed to add two licences to that list, for crates and npm packages alike:
  - **0BSD**, for `tslib`, which ships through React Aria;
  - **BlueOak-1.0.0**, for `glob`, `minimatch`, `lru-cache`, `minipass` and `path-scurry`, which Storybook's docgen uses at build time.
- Aaron also allowed `caniuse-lite` (CC-BY-4.0) as a single exception. It is browser support data that Babel reads inside Storybook at build time, and it is never shipped.

**First component.** `Button`, on React Aria's button, comes in four variants: primary, secondary, quiet and danger. It can have an icon from Lucide, or be icon-only. An icon-only button must have an `aria-label`, and the types enforce it. The focus ring shows for keyboard focus only.

## Why

- **Fonts:** bundled files are the only option under the content security policy (decision 0014). Subsets keep the app small: Latin and Latin Extended cover English and French, the languages planned (spec 11).
- **Shared tokens:** without them, a component would write `13px` and break the rule that every value comes from a token. Adding the sizes to each theme would let a theme change reading text, which spec 9.7 rules out.
- **Story tests in the container:** decision 0016 gives the reasons. Checking axe in every theme found nothing in Button, but it is the check that catches a wrong token pair.
- **Licence checks:** CI checked crates only. With Storybook the workspace gained about 190 npm packages, and the rule in CLAUDE.md applies to them as much as to crates.

The checks were proved by breaking them:

- Wider button padding failed the seven affected stories' screenshots, with diff images.
- A low-contrast colour on the quiet button failed axe, naming the theme and size class.
- Removing the `caniuse-lite` exception failed the npm licence check.
- Probing the token check with literal colours, sizes and weights failed on each.

## Consequences

- Spec 9.2 and 9.7 record the decisions above.
- **The app:** when the app moves onto the components, it imports `fonts.css`, and its bundle carries the four `OFL.txt` files and an acknowledgements list (decision 0014).
- **Baselines:** each new story adds nine baselines, one per theme and size class, at about 2.5 KB each.
- **`pnpm test:visual`** needs Docker. The first run downloads the image (about 2 GB) and installs the workspace inside it; later runs reuse a pnpm store volume.
