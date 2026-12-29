/**
 * Telling the server when the person is away, and letting it reach them there (spec 8.6, 5.10,
 * decision 0144).
 *
 * - Idle: after 2 minutes with no key, pointer or touch, or as soon as the app is hidden, each
 *   account tells its server the person is not using this device; the next use tells it they
 *   are again. The server pushes to their phone only while they use none of their devices.
 * - Push, on iOS: once an account has first caught up, iOS asks the person whether Scribant
 *   may notify them, and registers with Apple; each account gives its server the token, or an
 *   empty one if the person said no, so that nothing is pushed.
 */

import { useEffect, useRef } from "react";
import * as bridge from "@scribant/bridge";
import type { AccountView, ShellPushRegistered } from "@scribant/bridge";

/** How long without a key, pointer or touch before the person counts as away (spec 8.6). */
export const IDLE_AFTER_MS = 2 * 60 * 1000;

/** What use is: anything the person does with a key, a pointer or a finger. */
export const USE_EVENTS = ["keydown", "pointerdown", "pointermove", "wheel", "touchstart"] as const;

/** Where use is heard, and whether the app is in sight: the window and its document. */
export interface Surroundings {
  addEventListener(type: string, listener: () => void, options?: { passive?: boolean; capture?: boolean }): void;
  removeEventListener(type: string, listener: () => void, options?: { capture?: boolean }): void;
}

export interface Visibility extends Surroundings {
  readonly visibilityState: string;
}

export interface Timers {
  setTimeout(handler: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
}

/**
 * Watches for use and reports each change: `false` once the person has been away for
 * [`IDLE_AFTER_MS`] or the app is hidden, `true` at the next use. Starts as in use, as the
 * server does. Returns the function that stops watching.
 */
export function watchIdle(window: Surroundings, document: Visibility, report: (active: boolean) => void, timers: Timers): () => void {
  let active = true;
  let timer: unknown = null;
  const away = (): void => {
    timer = null;
    if (active) {
      active = false;
      report(false);
    }
  };
  const used = (): void => {
    if (document.visibilityState === "hidden") return;
    if (timer !== null) timers.clearTimeout(timer);
    timer = timers.setTimeout(away, IDLE_AFTER_MS);
    if (!active) {
      active = true;
      report(true);
    }
  };
  const shown = (): void => {
    if (document.visibilityState === "hidden") {
      if (timer !== null) timers.clearTimeout(timer);
      away();
    } else {
      used();
    }
  };
  for (const type of USE_EVENTS) window.addEventListener(type, used, { passive: true, capture: true });
  document.addEventListener("visibilitychange", shown);
  timer = timers.setTimeout(away, IDLE_AFTER_MS);
  return () => {
    for (const type of USE_EVENTS) window.removeEventListener(type, used, { capture: true });
    document.removeEventListener("visibilitychange", shown);
    if (timer !== null) timers.clearTimeout(timer);
  };
}

/** The ids of the accounts connected now: the ones a server hears from. */
function live(accounts: readonly AccountView[]): string[] {
  return accounts.filter((a) => a.connection.kind === "live").map((a) => a.id);
}

/**
 * Tells each account's server whether the person is using this device. A server begins each
 * connection counting them as in use, so an account that connects while they are away is told
 * again.
 */
export function useIdleReporting(accounts: readonly AccountView[]): void {
  const active = useRef(true);
  const ids = useRef<readonly string[]>([]);
  ids.current = live(accounts);

  useEffect(() => {
    const tell = (id: string, now: boolean): void => {
      bridge.setActive(id, now).catch((error: unknown) => console.error("telling the server whether this device is in use", error));
    };
    return watchIdle(
      window,
      document,
      (now) => {
        active.current = now;
        for (const id of ids.current) tell(id, now);
      },
      { setTimeout: (f, ms) => window.setTimeout(f, ms), clearTimeout: (h) => window.clearTimeout(h as number) },
    );
  }, []);

  const connected = ids.current.join(" ");
  const told = useRef<ReadonlySet<string>>(new Set());
  useEffect(() => {
    const now = new Set(connected === "" ? [] : connected.split(" "));
    if (!active.current) {
      for (const id of now) {
        if (!told.current.has(id)) {
          bridge.setActive(id, false).catch((error: unknown) => console.error("telling the server this device is not in use", error));
        }
      }
    }
    told.current = now;
  }, [connected]);
}

/** What each account gives its server for an answer from iOS: none if iOS could not register. */
export function pushRegistration(answer: ShellPushRegistered): { token: string; environment: string } | null {
  switch (answer.kind) {
    case "token":
      return { token: answer.token, environment: answer.environment };
    case "denied":
      return { token: "", environment: "" };
    case "failed":
      return null;
  }
}

let registering: Promise<ShellPushRegistered> | null = null;

/**
 * On iOS: once an account has first caught up, asks iOS to register for push, once a launch,
 * and gives the answer to each account as it connects.
 */
export function usePushRegistration(accounts: readonly AccountView[], ios: boolean): void {
  const given = useRef(new Set<string>());
  const connected = ios ? live(accounts).join(" ") : "";
  useEffect(() => {
    if (connected === "") return;
    registering ??= bridge.shellRegisterPush({});
    let current = true;
    registering
      .then((answer) => {
        const registration = pushRegistration(answer);
        if (!current || registration === null) return;
        for (const id of connected.split(" ")) {
          if (given.current.has(id)) continue;
          given.current.add(id);
          bridge.registerPush(id, registration.token, registration.environment).catch((error: unknown) => {
            given.current.delete(id);
            console.error("giving the server this phone's push token", error);
          });
        }
      })
      .catch((error: unknown) => console.error("registering for push", error));
    return () => {
      current = false;
    };
  }, [connected]);
}
