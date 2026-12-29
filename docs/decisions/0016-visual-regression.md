# 0016: Visual regression tests

- **Date:** 2026-11-13
- **Status:** Accepted. Aaron left the technical choices to Claude.
- **Spec sections:** 9.2

## Question

Spec 9.2 asks for every component in Storybook, with examples for each theme and size class, and visual regression tests on every change. It also asks for automated accessibility checks (axe) on every build. Which tool takes and compares the screenshots, and where does it run?

## Decision

**Storybook's Vitest addon runs every story as a test, in Playwright's WebKit, and compares a screenshot of each.** The comparison uses Vitest's `toMatchScreenshot`.

- **One test run, three checks.** Each story's test renders it, runs its interactions, runs axe (Storybook's accessibility addon), and compares its screenshot with the baseline. Each story renders in each of the three themes and each size class: iPhone, iPad and Mac window widths.
- **WebKit.** The Mac and iOS apps render in WKWebView, so the screenshots use Playwright's WebKit build, the nearest engine CI can run. Chromium and Firefox are not screenshotted. WebView2 and WebKitGTK are added when the Windows and Linux apps begin.
- **Steady pixels.** Tests run on Linux, inside Playwright's container image pinned to the same version as `@playwright/test`. Nothing is left to the machine's own fonts:
  - fonts load from the bundled files (decision 0014), never from system fonts;
  - animations are off, and the clock is fixed;
  - the comparison allows a small, fixed threshold for anti-aliasing, and no more.
- **The baselines are in the repository**, beside the stories. Changing one is a change like any other: it shows in the pull request's diff, and a person approves it. CI never updates the baselines itself.
- **Updating them:** `pnpm test:visual --update` runs the same container locally, so the new images match CI's.
- **No hosted service.** Hosted services such as Chromatic upload every rendered screen to a third party. Coldline's perimeter is closed (spec 2), and its UI should not leave its own infrastructure, even in tests.

Versions when this was decided, all on the allowed licence list:

| Package | Version | Licence |
| --- | --- | --- |
| `storybook`, `@storybook/react-vite`, `@storybook/addon-vitest` | 10.6.7 | MIT |
| `@vitest/browser-playwright` | 5.1.0 | MIT |
| `@playwright/test` | 1.65.0 | Apache-2.0 |

The packages are added when the component library starts (spec 6.1: a dependency arrives with its phase).

## Why

- **Stories are the tests.** One set of examples, written once, serves the documentation, the interaction tests, the accessibility check and the screenshots. A separate screenshot tool such as BackstopJS, Loki or reg-suit would need its own list of pages to visit, which drifts from the stories.
- **It is Storybook's own path.** Storybook 10 recommends its Vitest addon for testing stories, so the combination is maintained together.
- **Pinned rendering** is what keeps screenshot tests from failing at random. A pinned container and bundled fonts remove the usual causes: different fonts, font smoothing and browser builds.

## Consequences

- **The component library work** adds Storybook, the Vitest addon, the accessibility addon and Playwright. It also adds a CI job running the stories in the pinned container on every change outside `docs/` and `spikes/`.
- **WebKit on Linux is not WKWebView.** Small differences from the real Mac app remain. The design review in Phase 0 is done on real Apple devices, and so is the manual audit before each release (spec 9.2).
- **Baseline images add to the repository's size.** They are small PNGs, a few per story. If they grow large, Git LFS can hold them.
