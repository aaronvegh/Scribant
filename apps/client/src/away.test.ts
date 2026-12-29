import assert from "node:assert/strict";
import { test } from "node:test";

import { IDLE_AFTER_MS, pushRegistration, USE_EVENTS, watchIdle, type Surroundings, type Timers, type Visibility } from "./away.ts";

/** A window, a document and a clock the test moves by hand. */
function world(): {
  window: Surroundings & { fire(type: string): void };
  document: Visibility & { hide(hidden: boolean): void };
  timers: Timers & { pass(ms: number): void };
  reports: boolean[];
} {
  const listeners = new Map<string, Set<() => void>>();
  const on = (type: string, f: () => void): void => {
    if (!listeners.has(type)) listeners.set(type, new Set());
    listeners.get(type)?.add(f);
  };
  const off = (type: string, f: () => void): void => {
    listeners.get(type)?.delete(f);
  };
  const fire = (type: string): void => {
    for (const f of listeners.get(type) ?? []) f();
  };
  let state = "visible";
  let now = 0;
  let next = 0;
  const pending = new Map<number, { at: number; f: () => void }>();
  return {
    window: { addEventListener: on, removeEventListener: off, fire },
    document: {
      get visibilityState() {
        return state;
      },
      addEventListener: on,
      removeEventListener: off,
      hide(hidden) {
        state = hidden ? "hidden" : "visible";
        fire("visibilitychange");
      },
    },
    timers: {
      setTimeout(f, ms) {
        next += 1;
        pending.set(next, { at: now + ms, f });
        return next;
      },
      clearTimeout(h) {
        pending.delete(h as number);
      },
      pass(ms) {
        now += ms;
        for (const [h, { at, f }] of [...pending]) {
          if (at <= now) {
            pending.delete(h);
            f();
          }
        }
      },
    },
    reports: [],
  };
}

test("two minutes without use is away, and the next use is back", () => {
  const w = world();
  const stop = watchIdle(w.window, w.document, (active) => w.reports.push(active), w.timers);
  w.timers.pass(IDLE_AFTER_MS - 1);
  assert.deepEqual(w.reports, []);
  // Any use puts the two minutes off.
  w.window.fire("pointermove");
  w.timers.pass(IDLE_AFTER_MS - 1);
  assert.deepEqual(w.reports, []);
  w.timers.pass(1);
  assert.deepEqual(w.reports, [false]);
  // Away is said once, however long it lasts.
  w.timers.pass(IDLE_AFTER_MS * 3);
  assert.deepEqual(w.reports, [false]);
  w.window.fire("keydown");
  assert.deepEqual(w.reports, [false, true]);
  w.window.fire("keydown");
  assert.deepEqual(w.reports, [false, true]);
  stop();
  w.timers.pass(IDLE_AFTER_MS);
  w.window.fire("keydown");
  assert.deepEqual(w.reports, [false, true], "nothing once stopped");
});

test("hidden is away at once, and shown again is back", () => {
  const w = world();
  watchIdle(w.window, w.document, (active) => w.reports.push(active), w.timers);
  w.document.hide(true);
  assert.deepEqual(w.reports, [false]);
  // Use heard while hidden, such as a touch as it goes, does not count.
  w.window.fire("touchstart");
  assert.deepEqual(w.reports, [false]);
  w.document.hide(false);
  assert.deepEqual(w.reports, [false, true]);
  w.timers.pass(IDLE_AFTER_MS);
  assert.deepEqual(w.reports, [false, true, false]);
});

test("use is a key, a pointer, a wheel or a touch", () => {
  assert.deepEqual([...USE_EVENTS].sort(), ["keydown", "pointerdown", "pointermove", "touchstart", "wheel"]);
});

test("each account is given the token, or nothing to push to if the person said no", () => {
  assert.deepEqual(pushRegistration({ kind: "token", token: "ab12", environment: "production" }), { token: "ab12", environment: "production" });
  assert.deepEqual(pushRegistration({ kind: "denied" }), { token: "", environment: "" });
  assert.equal(pushRegistration({ kind: "failed" }), null);
});
