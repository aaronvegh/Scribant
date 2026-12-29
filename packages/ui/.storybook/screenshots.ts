/**
 * The visual and accessibility check every story gets in the tests (spec 9.2, decision 0016).
 *
 * After a story renders and its interactions run, it is shown in each size class, in both modes
 * of Fjord, the one theme that is built and checked for now (decision 0173). In each, axe checks
 * it, because a component that pairs the wrong tokens can pass in one mode and fail in the other.
 * The other four themes stay in the tokens, where the token build still checks their contrast.
 *
 * Its screenshot is compared with the baseline in `__screenshots__` beside the stories, in
 * Fjord's light mode: the two modes share fonts and shape and differ only in colours, which axe
 * and the token build check. A story that shows the whole look, such as the shell, asks for
 * both modes (decision 0105).
 */

import { defaultFamily, defaultTheme, type Theme } from "@scribant/tokens";
import type { ProjectAnnotations, Renderer } from "storybook/internal/types";
import axe from "axe-core";
import { expect } from "vitest";
import { page } from "vitest/browser";

import { idiomOf, setIdiom } from "./idiom.ts";

/** iPhone, iPad and Mac window widths (spec 9.2). */
export const sizeClasses = [
  { id: "iphone", width: 402, height: 874 },
  { id: "ipad", width: 820, height: 1180 },
  { id: "mac", width: 1440, height: 900 },
] as const;

export type SizeClass = (typeof sizeClasses)[number]["id"];

/**
 * Other sizes a story can ask for by name, and no story gets unasked: the iPad held sideways and
 * in half of that, and the iPhone Duo closed, open, and open and turned sideways (decision 0123).
 * The Duo's are its two displays as its simulator reports them, in points at 3x.
 */
export const namedSizes = [
  { id: "ipad-landscape", width: 1180, height: 820 },
  { id: "ipad-half", width: 590, height: 820 },
  { id: "duo-closed", width: 466, height: 678 },
  { id: "duo-open", width: 669, height: 951 },
  { id: "duo-sideways", width: 951, height: 669 },
] as const;

type Size = { readonly id: string; readonly width: number; readonly height: number };
const everySize: readonly Size[] = [...sizeClasses, ...namedSizes];

/**
 * Story parameters the tests read:
 *
 * - `sizeClasses`: the size classes a story is shown in, when it is meant for only some (an
 *   iPhone bar, say). All three by default. A story can name one of `namedSizes` here too.
 * - `playSize`: the size class, or named size, its interactions run in. Mac by default.
 * - `screenshots: false`: no screenshots or axe sweep, for a story that only tests behaviour.
 * - `everyMode: true`: screenshots in both of Fjord's modes, not only its light one, for a
 *   story that shows the whole look.
 * - `pagesInOne: true`: two pages in one document, as a mockup of iOS's two columns has, so
 *   that axe does not count their main landmarks as one document's (decision 0132).
 * - `overlay: true`: the whole page is checked and photographed, not only the story, because the
 *   story leaves a popover open and popovers render outside it, at the end of the page.
 * - `largeText: false`: no pass at Dynamic Type's 200%, for a story drawn only for the Mac's
 *   pointer that names touch sizes for another reason.
 *
 * A story shown at a touch size is also shown at the narrowest of them with Dynamic Type at 200%
 * (plan, phase 3 step 14): axe checks it, the page must not scroll sideways (WCAG's reflow),
 * and it is photographed in the default theme.
 */
function sizesFor(parameters: Record<string, unknown>): readonly Size[] {
  const wanted = parameters["sizeClasses"];
  return Array.isArray(wanted) ? everySize.filter((size) => wanted.includes(size.id)) : sizeClasses;
}

function playSizeFor(parameters: Record<string, unknown>): Size {
  const wanted = parameters["playSize"];
  return everySize.find((size) => size.id === wanted) ?? sizeClasses[2];
}

/**
 * The root's font size under touch with Dynamic Type at 200%: twice iOS's Body at its default
 * 17 points, which every size under touch is a multiple of (decision 0132).
 */
const LARGE_TEXT = "34px";

/** The narrowest touch size a story is shown in, for its pass with large text. */
function largeTextSizeFor(parameters: Record<string, unknown>): Size | null {
  if (parameters["largeText"] === false) return null;
  const touch = sizesFor(parameters).filter((size) => idiomOf(size.id) === "touch");
  return touch.reduce<Size | null>((narrowest, size) => (narrowest === null || size.width < narrowest.width ? size : narrowest), null);
}

/**
 * WCAG's reflow (1.4.10): at large text the page does not scroll sideways. What scrolls within
 * itself, as a board or a table does, may; the page as a whole may not.
 */
function checkReflow(where: string): void {
  const page = document.documentElement;
  if (page.scrollWidth <= page.clientWidth + 1) return;
  // Name the innermost elements that reach past the page's edge, so a failure says where to look.
  const past = [...document.body.querySelectorAll<HTMLElement>("*")].filter(
    (element) => element.getBoundingClientRect().right > page.clientWidth + 1,
  );
  const innermost = past
    .filter((element) => !past.some((other) => other !== element && element.contains(other)))
    .slice(0, 5)
    .map((element) => `${element.tagName.toLowerCase()}.${[...element.classList].join(".")} (${Math.round(element.getBoundingClientRect().right)})`);
  const message = `${where}: the page scrolls sideways at Dynamic Type's 200%, past ${page.clientWidth} by ${innermost.join(", ")}`;
  // Logged as well, since the runner shows one message for failures that end in the same place.
  console.warn(message);
  expect(page.scrollWidth, message).toBeLessThanOrEqual(page.clientWidth + 1);
}

/** The themes every story is checked in: Fjord's two modes (decision 0173). */
const checked: readonly Theme[] = [defaultFamily.light, defaultFamily.dark];

/** The mode every story is photographed in. */
const pictured: ReadonlySet<Theme> = new Set([defaultFamily.light]);

const WCAG = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];

const frame = (): Promise<void> => new Promise((resolve) => requestAnimationFrame(() => resolve()));

/** How many frames the page must go without changes to count as settled. */
const QUIET_FRAMES = 3;
/** The most frames to wait, so a page that keeps changing still gets its screenshot (and fails). */
const MAX_FRAMES = 120;

/**
 * Waits for the fonts the current theme needs, then until the page has gone `QUIET_FRAMES`
 * frames without a change, to its DOM or by an animation. Two frames were enough for most
 * stories, but not for a component that lays itself out over several frames after a resize, as a
 * virtualized list does when it measures its rows.
 */
async function settled(): Promise<void> {
  await document.fonts.ready;
  let quiet = 0;
  const observer = new MutationObserver(() => {
    quiet = 0;
  });
  observer.observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true });
  try {
    for (let frames = 0; quiet < QUIET_FRAMES && frames < MAX_FRAMES; frames += 1) {
      await frame();
      // A CSS animation or transition changes the page without changing the DOM: a sheet
      // sliding in when the size class changes, say. On a slow runner the screenshot caught it
      // part-way, so the page is not quiet while one that ends is still running.
      quiet = moving() ? 0 : quiet + 1;
    }
  } finally {
    observer.disconnect();
  }
}

/**
 * Whether an animation or transition that ends is running. One that repeats forever never
 * settles, so it is left out.
 */
function moving(): boolean {
  return document.getAnimations().some((animation) => {
    const end = animation.effect?.getComputedTiming().endTime;
    return animation.playState === "running" && typeof end === "number" && Number.isFinite(end);
  });
}

/**
 * The axe rules a story turns off, by `pagesInOne: true`: a mockup of two columns on iOS holds
 * the main page and the detail column's page in one document, where the app has two web views,
 * so each page's one main landmark is two here (decision 0132).
 */
const PAGES_IN_ONE = ["landmark-no-duplicate-main", "landmark-unique"];

async function checkAccessibility(element: Element, where: string, parameters: Record<string, unknown>): Promise<void> {
  const off = parameters["pagesInOne"] === true ? Object.fromEntries(PAGES_IN_ONE.map((id) => [id, { enabled: false }])) : {};
  const results = await axe.run(element, { runOnly: { type: "tag", values: WCAG }, rules: off });
  const found = results.violations.map(
    (violation) =>
      `${violation.id} (${violation.impact ?? "unknown"}): ${violation.help}\n` +
      violation.nodes.map((node) => `    ${node.target.join(" ")}: ${node.html}`).join("\n"),
  );
  expect(found, `axe found violations in ${where}`).toEqual([]);
}

export const screenshots: ProjectAnnotations<Renderer> = {
  async beforeEach({ parameters }) {
    const size = playSizeFor(parameters);
    await page.viewport(size.width, size.height);
    setIdiom(size.id);
    document.documentElement.dataset["theme"] = defaultTheme.id;
  },
  async afterEach({ canvasElement, id, parameters }) {
    if (parameters["screenshots"] === false) {
      return;
    }
    const root = document.documentElement;
    const subject = parameters["overlay"] === true ? document.body : canvasElement;
    try {
      for (const size of sizesFor(parameters)) {
        await page.viewport(size.width, size.height);
        setIdiom(size.id);
        for (const theme of checked) {
          root.dataset["theme"] = theme.id;
          await settled();
          const where = `${id}, ${theme.name}, ${size.id}`;
          await checkAccessibility(subject, where, parameters);
          if (parameters["everyMode"] === true || pictured.has(theme)) {
            await expect.element(subject).toMatchScreenshot(`${id}/${theme.id}-${size.id}`);
          }
        }
      }
      const large = largeTextSizeFor(parameters);
      if (large !== null) {
        await page.viewport(large.width, large.height);
        setIdiom(large.id);
        root.dataset["theme"] = defaultTheme.id;
        root.style.fontSize = LARGE_TEXT;
        await settled();
        const where = `${id}, ${defaultTheme.name}, ${large.id}, Dynamic Type 200%`;
        // The picture comes first, so that a page which fails the checks can be seen.
        await expect.element(subject).toMatchScreenshot(`${id}/${defaultTheme.id}-${large.id}-200`);
        await checkAccessibility(subject, where, parameters);
        checkReflow(where);
      }
    } finally {
      root.dataset["theme"] = defaultTheme.id;
      root.style.removeProperty("font-size");
      delete root.dataset["idiom"];
    }
  },
};
