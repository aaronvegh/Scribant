/**
 * Timings for the performance budgets of spec 9.4 (decision 0089), taken only when the app was
 * started to measure them, as `scripts/measure-mac.sh` starts it. Otherwise every function here
 * returns at once, and nothing is timed.
 *
 * A timing starts when the person acts and ends once what they asked for has been painted: the
 * next frame after it is on the page. The shell logs each one; nothing is kept anywhere else.
 */

import * as bridge from "@scribant/bridge";

export type Measured = "switch-conversation" | "switch-mailbox" | "send" | "search" | "scroll";

let on = false;
const begun = new Map<string, { at: number; data: unknown }>();

/** Asks the shell whether to measure, and if so, starts watching scrolling. Called once, at start. */
export function startMeasuring(): void {
  bridge
    .measuring()
    .then((measuring) => {
      on = measuring;
      if (on) watchScrolling();
    })
    .catch((error: unknown) => console.error("asking whether to measure", error));
}

/** Starts timing `what` for `key`, with `data` to recognise its end by. */
export function begin(what: Measured, key: string, data?: unknown): void {
  if (!on) return;
  begun.set(`${what}\n${key}`, { at: performance.now(), data });
}

/** The data `what` for `key` was begun with, while it is being timed. */
export function timing(what: Measured, key: string): { data: unknown } | undefined {
  return on ? begun.get(`${what}\n${key}`) : undefined;
}

/**
 * Ends timing `what` for `key` once the page has been painted, and logs it. With `arrived`, when
 * the core's result reached the page, the detail splits the time: until it arrived, until React
 * had drawn it (now), and the rest is the browser painting.
 */
export function painted(what: Measured, key: string, arrived?: number): void {
  if (!on) return;
  const started = begun.get(`${what}\n${key}`);
  if (started === undefined) return;
  begun.delete(`${what}\n${key}`);
  const drawn = performance.now();
  const detail = arrived === undefined ? "" : `arrived=${Math.round(arrived - started.at)} drawn=${Math.round(drawn - started.at)}`;
  afterPaint(() => report(what, performance.now() - started.at, detail));
}

/** Times a request that ends when it answers, such as a search. */
export function timed<T>(what: Measured, request: Promise<T>): Promise<T> {
  if (!on) return request;
  const at = performance.now();
  return request.then((answer) => {
    report(what, performance.now() - at, "");
    return answer;
  });
}

/** Says the first view the person can use has been painted: the cold start's end. */
export function usable(): void {
  if (!on) return;
  afterPaint(() => {
    bridge.measureUsable().catch((error: unknown) => console.error("measuring the start", error));
  });
}

function report(what: Measured, millis: number, detail: string): void {
  bridge.measured(what, millis, detail).catch((error: unknown) => console.error("measuring", what, error));
}

/** Runs `then` after the next frame has been painted. */
function afterPaint(then: () => void): void {
  requestAnimationFrame(() => setTimeout(then, 0));
}

/** A frame slower than this missed 60 frames a second by enough to be seen. */
const SLOW_FRAME = 25;
/** A scroll ends after this long without a scroll event. */
const SCROLL_ENDS = 200;
/** A scroll this short says nothing about the frame rate. */
const SHORTEST_SCROLL = 300;

/** Times the frames while anything scrolls, and logs each scroll's frame rate. */
function watchScrolling(): void {
  let scrolling: { start: number; last: number; lastEvent: number; frames: number; slow: number } | null = null;
  const frame = (now: number): void => {
    if (scrolling === null) return;
    if (now - scrolling.last > SLOW_FRAME) scrolling.slow += 1;
    scrolling.frames += 1;
    scrolling.last = now;
    if (now - scrolling.lastEvent > SCROLL_ENDS) {
      const { start, frames, slow } = scrolling;
      scrolling = null;
      const millis = now - start;
      if (millis >= SHORTEST_SCROLL) {
        const fps = Math.round((frames * 1000) / millis);
        report("scroll", millis, `fps=${fps} frames=${frames} slow=${slow}`);
      }
      return;
    }
    requestAnimationFrame(frame);
  };
  document.addEventListener(
    "scroll",
    () => {
      const now = performance.now();
      if (scrolling === null) {
        scrolling = { start: now, last: now, lastEvent: now, frames: 0, slow: 0 };
        requestAnimationFrame(frame);
      } else {
        scrolling.lastEvent = now;
      }
    },
    { capture: true, passive: true },
  );
}
