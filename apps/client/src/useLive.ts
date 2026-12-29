import { useEffect, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { LiveQuery, LiveResult } from "@scribant/bridge";

import { LiveQueries } from "./live.ts";

/** The app's one set of live queries. */
const queries = new LiveQueries(bridge);

/** The value a query of this kind gives. */
export type LiveValue<K extends LiveQuery["kind"]> = Extract<LiveResult, { kind: K }>["value"];

/**
 * A live query's state: still loading, its latest value, or why it could not start. A value
 * is `stale` while it is an earlier query's, kept on screen until this one's arrives.
 */
export type Live<T> = { state: "loading" } | { state: "ready"; value: T; stale?: boolean; at?: number } | { state: "failed"; error: unknown };

/**
 * The latest result of `query` on `account`, kept up to date by the core (spec 9.2). Pass
 * `null` to watch nothing, for a query that waits on something else.
 *
 * When the query changes, it is loading until its first result arrives. With `keep`, a query
 * that changes within the same `keep` shows the last one's value meanwhile, marked `stale`:
 * a conversation's window growing keeps its messages on screen (decision 0089).
 */
export function useLive<Q extends LiveQuery>(account: string, query: Q | null, keep?: string): Live<LiveValue<Q["kind"]>> {
  const json = query === null ? null : JSON.stringify(query);
  const key = json === null ? null : `${account}\n${json}`;
  const group = keep === undefined ? undefined : `${account}\n${keep}`;
  const [live, setLive] = useState<{ key: string | null; group: string | undefined; live: Live<LiveValue<Q["kind"]>> }>({
    key,
    group,
    live: { state: "loading" },
  });

  useEffect(() => {
    setLive((now) => (group !== undefined && now.group === group ? now : { key, group, live: { state: "loading" } }));
    if (json === null) return;
    const watched = JSON.parse(json) as Q;
    return queries.subscribe(
      account,
      watched,
      (result) => {
        if (result.kind === watched.kind) {
          // `at`: when it arrived, for the timings (decision 0089).
          setLive({ key, group, live: { state: "ready", value: result.value as LiveValue<Q["kind"]>, at: performance.now() } });
        }
      },
      (error) => setLive({ key, group, live: { state: "failed", error } }),
    );
  }, [account, json, key, group]);

  // A result for a query the screen has moved on from is not shown, unless it is kept.
  if (live.key === key) return live.live;
  if (group !== undefined && live.group === group && live.live.state === "ready") {
    return { state: "ready", value: live.live.value, stale: true };
  }
  return { state: "loading" };
}

/**
 * The latest result of `query` on each of `accounts`, by account: for what shows every org
 * together, such as Home. An account still loading, or whose query failed, is left out.
 */
export function useLiveEach<Q extends LiveQuery>(accounts: readonly string[], query: Q): ReadonlyMap<string, LiveValue<Q["kind"]>> {
  const json = JSON.stringify(query);
  const key = `${accounts.join("\n")}\n${json}`;
  const [live, setLive] = useState<{ key: string; values: ReadonlyMap<string, LiveValue<Q["kind"]>> }>({ key, values: NOTHING });

  useEffect(() => {
    setLive({ key, values: NOTHING });
    const watched = JSON.parse(json) as Q;
    const stops = key
      .split("\n")
      .slice(0, -1)
      .map((account) =>
        queries.subscribe(
          account,
          watched,
          (result) => {
            if (result.kind !== watched.kind) return;
            setLive((now) => {
              if (now.key !== key) return now;
              const values = new Map<string, LiveValue<Q["kind"]>>(now.values);
              values.set(account, result.value as LiveValue<Q["kind"]>);
              return { key, values };
            });
          },
          (error) => console.error("watching", watched.kind, "for", account, error),
        ),
      );
    return () => {
      for (const stop of stops) stop();
    };
  }, [json, key]);

  return live.key === key ? live.values : NOTHING;
}

/** No results yet: one map, so that what is worked out from it is not worked out again. */
const NOTHING: ReadonlyMap<string, never> = new Map<string, never>();

/**
 * The latest result of each of `queries` on `account`, in their order; one still loading, or
 * whose query failed, is null. For a screen that shows several at once, as the Docs browser's
 * columns do.
 */
export function useLiveMany<Q extends LiveQuery>(account: string, queries_: readonly Q[]): readonly (LiveValue<Q["kind"]> | null)[] {
  const json = JSON.stringify(queries_);
  const key = `${account}\n${json}`;
  // Each value is the result of the query at its place, of that query's kind.
  const [live, setLive] = useState<{ key: string; values: readonly unknown[] }>({ key, values: [] });

  useEffect(() => {
    const watched = JSON.parse(json) as Q[];
    setLive({ key, values: watched.map(() => null) });
    const stops = watched.map((query, index) =>
      queries.subscribe(
        account,
        query,
        (result) => {
          if (result.kind !== query.kind) return;
          setLive((now) => {
            if (now.key !== key) return now;
            const values = [...now.values];
            values[index] = result.value;
            return { key, values };
          });
        },
        (error) => console.error("watching", query.kind, "for", account, error),
      ),
    );
    return () => {
      for (const stop of stops) stop();
    };
  }, [account, json, key]);

  return live.key === key ? (live.values as readonly (LiveValue<Q["kind"]> | null)[]) : queries_.map(() => null);
}
