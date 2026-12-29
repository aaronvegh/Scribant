/**
 * The story tests (decision 0016): every story runs in Playwright's WebKit with its
 * interactions, axe and a screenshot per theme and size class (.storybook/screenshots.ts).
 *
 * They run only on Linux, in the pinned Playwright container, so that every machine renders the
 * same pixels: `pnpm test:visual` from the repository root starts it.
 */

import { resolve } from "node:path";

import { storybookTest } from "@storybook/addon-vitest/vitest-plugin";
import { playwright } from "@vitest/browser-playwright";
import { defineConfig } from "vitest/config";

if (process.platform !== "linux") {
  throw new Error("the story tests run in the pinned container: use `pnpm test:visual` from the repository root");
}

export default defineConfig({
  plugins: [storybookTest({ configDir: ".storybook" })],
  // React Aria's virtualizer draws every row when NODE_ENV is "test", unless VIRT_ON is set. The
  // stories test real virtualization, so it stays on (spec 9.4).
  define: { "process.env.VIRT_ON": JSON.stringify("1") },
  test: {
    name: "storybook",
    // The test server writes screenshots, so only the browser on this machine may reach it.
    // Storybook's plugin turns writing off unless it is allowed here; running commands stays
    // off.
    api: { host: "127.0.0.1", allowWrite: true, allowExec: false },
    setupFiles: [".storybook/vitest.setup.ts"],
    // Four browser pages at once. One per CPU on a large machine filled the container's memory
    // and slowed pages enough to break timing (decision 0021). CI's job asks for fewer
    // (STORY_WORKERS): its runner shares 8 GiB with a second runner, and four pages beside a
    // build there ran the machine out of memory twice (2026-11-23 and 2026-11-25).
    maxWorkers: Number(process.env.STORY_WORKERS) || 4,
    // A story takes a screenshot, with an axe check, in every theme and size class: six or more
    // after its interactions. On CI's runner that can pass 15 seconds, Vitest's default.
    testTimeout: 60_000,
    // In CI, a story that fails is tried once more before the run fails, and a pass on the retry
    // is reported as flaky, by name, so it is still fixed; locally a failure is final (decision
    // 0095).
    retry: process.env.CI ? 1 : 0,
    browser: {
      enabled: true,
      headless: true,
      provider: playwright(),
      instances: [{ browser: "webkit" }],
      expect: {
        toMatchScreenshot: {
          // __screenshots__/Button/<story>/<theme>-<size>-webkit-linux.png, beside the stories. The
          // folder drops ".stories.tsx" so that Storybook does not take it for a story file.
          resolveScreenshotPath: ({ arg, browserName, platform, ext, root, testFileDirectory, testFileName, screenshotDirectory }) =>
            resolve(
              root,
              testFileDirectory,
              screenshotDirectory,
              testFileName.replace(/\.stories\.tsx$/, ""),
              `${arg}-${browserName}-${platform}${ext}`,
            ),
          // The page has settled before each screenshot (.storybook/screenshots.ts), so two
          // captures in a row match unless the browser is starved. On CI's shared runner one
          // capture has taken 13 seconds, past the 5 seconds Vitest allows by default.
          timeout: 30_000,
          comparatorName: "pixelmatch",
          // Anti-aliasing only: no pixel may differ by more than pixelmatch's colour threshold.
          comparatorOptions: { threshold: 0.1, allowedMismatchedPixelRatio: 0 },
        },
      },
    },
  },
});
