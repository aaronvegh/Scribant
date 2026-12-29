/**
 * Setup for the story tests (decision 0016): Storybook's annotations, then steady pixels. Fonts
 * come only from the bundled files, animations and transitions are off, and the clock is fixed.
 */

import * as a11y from "@storybook/addon-a11y/preview";
import { setProjectAnnotations } from "@storybook/react-vite";
import { configure } from "storybook/test";
import { beforeAll, vi } from "vitest";

import preview from "./preview.tsx";
import { screenshots } from "./screenshots.ts";

const annotations = setProjectAnnotations([a11y, preview, screenshots]);

// A find or waitFor gives up after ten seconds, not one. Each ends as soon as what it waits for
// is there, so a passing story is no slower; the stories share a runner of six cores with a
// Rust build, and a second was not always enough (decision 0095).
configure({ asyncUtilTimeout: 10_000 });

/** Every family the themes name, which must come from the bundled files. */
const FAMILIES = ["Inter", "Space Grotesk", "Newsreader", "JetBrains Mono", "Chicago Kare"];
const FONT_ATTEMPTS = 10;
const FONT_RETRY_MS = 200;

beforeAll(async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-11-13T09:00:00Z"));

  const still = document.createElement("style");
  still.textContent = `*, *::before, *::after {
    animation: none !important;
    transition: none !important;
    caret-color: transparent !important;
  }`;
  document.head.append(still);

  // A cold browser can answer the first load before a face is ready, so ask again a few times
  // before deciding the files are missing.
  let missing = FAMILIES;
  for (let attempt = 0; attempt < FONT_ATTEMPTS && missing.length > 0; attempt += 1) {
    if (attempt > 0) {
      await new Promise((resolve) => setTimeout(resolve, FONT_RETRY_MS));
    }
    await Promise.all(
      missing.flatMap((family) => [
        document.fonts.load(`400 16px "${family}"`),
        document.fonts.load(`italic 400 16px "${family}"`),
      ]),
    );
    await document.fonts.ready;
    missing = missing.filter((family) => !document.fonts.check(`400 16px "${family}"`));
  }
  if (missing.length > 0) {
    throw new Error(`the bundled fonts did not load: ${missing.join(", ")}`);
  }

  await annotations.beforeAll?.();
});
