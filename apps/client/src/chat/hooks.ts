/**
 * What Chat's screen asks of the core beyond live queries: the person's verbs on a
 * conversation (decision 0059), and who is online and typing in a container (spec 8.1).
 */

import { useEffect, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { PresenceView } from "@scribant/bridge";

import { PresenceWatches } from "../presence.ts";
import type { Verbs } from "./logic.ts";

/**
 * The person's verbs on `object`: asked when it changes, and again when `refresh` does (its
 * version, the account's connection). Null while not known, which offers everything and leaves
 * the server to refuse.
 */
export function useVerbs(account: string, object: string | null, refresh: string): Verbs {
  const [verbs, setVerbs] = useState<{ readonly object: string; readonly verbs: ReadonlySet<string> } | null>(null);
  useEffect(() => {
    if (object === null) return;
    let live = true;
    bridge
      .verbs(account, object)
      .then((view) => {
        if (live) setVerbs({ object, verbs: new Set(view.verbs) });
      })
      .catch((error: unknown) => {
        // Offline with nothing kept, or gone: not known.
        console.debug("the user's verbs are not known", error);
      });
    return () => {
      live = false;
    };
  }, [account, object, refresh]);
  return verbs !== null && verbs.object === object ? verbs.verbs : null;
}

/** At most this many containers' presence is watched at once, of the 256 watches an account has. */
const MOST_WATCHED = 24;

const watches = new PresenceWatches(bridge);

/**
 * Who is online and typing in each of `containers`, as the server last said. A container is
 * missing while offline, or before the server has said.
 */
export function usePresence(account: string, containers: readonly string[]): ReadonlyMap<string, PresenceView> {
  const key = containers.slice(0, MOST_WATCHED).join(",");
  const [views, setViews] = useState<{ readonly account: string; readonly by: ReadonlyMap<string, PresenceView> }>({ account, by: new Map() });
  useEffect(() => {
    const watched = key === "" ? [] : key.split(",");
    let live = true;
    // What is no longer watched is no longer shown; what still is stays as it was.
    setViews((before) => ({ account, by: new Map(before.account === account ? [...before.by].filter(([container]) => watched.includes(container)) : []) }));
    const read = (container: string): void => {
      bridge
        .presence(account, container)
        .then((view) => {
          if (!live) return;
          setViews((before) => {
            const by = new Map(before.by);
            if (view === null) by.delete(container);
            else by.set(container, view);
            return { account, by };
          });
        })
        .catch((error: unknown) => console.debug("reading presence", error));
    };
    const releases = watched.map((container) => {
      const { watched: asked, release } = watches.watch(account, container);
      void asked.then(() => read(container));
      return release;
    });
    const stop = bridge.onChange((change) => {
      if (change.kind === "presence" && change.account === account && watched.includes(change.container)) {
        read(change.container);
      }
    });
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten());
      for (const release of releases) release();
    };
  }, [account, key]);
  return views.account === account ? views.by : NOBODY;
}

const NOBODY: ReadonlyMap<string, PresenceView> = new Map();

/** Something kept on this device only, for one person's convenience; absent if storage is not there. */
export function useRemembered<T>(key: string, fallback: T, valid: (value: unknown) => value is T): [T, (value: T) => void] {
  const read = (): T => {
    try {
      const raw = window.localStorage.getItem(key);
      if (raw === null) return fallback;
      const value: unknown = JSON.parse(raw);
      return valid(value) ? value : fallback;
    } catch {
      return fallback;
    }
  };
  const [state, setState] = useState<{ readonly key: string; readonly value: T }>(() => ({ key, value: read() }));
  const value = state.key === key ? state.value : read();
  const set = (next: T): void => {
    setState({ key, value: next });
    try {
      window.localStorage.setItem(key, JSON.stringify(next));
    } catch {
      // Not remembered; it is a convenience.
    }
  };
  return [value, set];
}
