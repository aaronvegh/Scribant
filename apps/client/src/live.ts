/**
 * Live queries from the UI's side (spec 9.2, decision 0043). The core runs each query and
 * sends a new result whenever it changes. This keeps one listener for all of them and hands
 * each result to its subscribers.
 *
 * The listener starts before the first watch. A result that arrives before its watch's id is
 * known is kept until the id is, so no change is lost between `watch` returning and the
 * subscriber hearing of it. Screens that watch the same query share one watch.
 */
import type { Change, LiveQuery, LiveResult, Watched } from "@scribant/bridge";

/** What the manager needs from the bridge, so that tests can stand in for it. */
export type LiveBridge = {
  watch(account: string, query: LiveQuery): Promise<Watched>;
  unwatch(account: string, watch: string): Promise<unknown>;
  onChange(handler: (change: Change) => void): Promise<() => void>;
};

type Shared = {
  readonly account: string;
  readonly key: string;
  watch: Promise<string>;
  result: LiveResult | null;
  readonly subscribers: Set<(result: LiveResult) => void>;
};

/** How many results it keeps for watches whose ids are not known yet. */
const MAX_EARLY = 64;

export class LiveQueries {
  private readonly bridge: LiveBridge;
  private listening: Promise<() => void> | null = null;
  private readonly byKey = new Map<string, Shared>();
  private readonly byId = new Map<string, Shared>();
  private readonly early = new Map<string, LiveResult>();

  constructor(bridge: LiveBridge) {
    this.bridge = bridge;
  }

  private listen(): Promise<() => void> {
    this.listening ??= this.bridge.onChange((change) => {
      if (change.kind === "accountRemoved") {
        // The core has dropped the account's watches with it.
        for (const [at, shared] of this.byId) {
          if (shared.account === change.account) {
            this.byId.delete(at);
            this.byKey.delete(shared.key);
          }
        }
        return;
      }
      if (change.kind !== "live") return;
      const at = `${change.account}/${change.watch}`;
      const shared = this.byId.get(at);
      if (shared !== undefined) {
        deliver(shared, change.result);
        return;
      }
      // Its watch has not returned yet: keep the newest result for when it does.
      this.early.delete(at);
      if (this.early.size >= MAX_EARLY) {
        const oldest = this.early.keys().next().value;
        if (oldest !== undefined) this.early.delete(oldest);
      }
      this.early.set(at, change.result);
    });
    return this.listening;
  }

  private start(account: string, query: LiveQuery, key: string): Shared {
    const shared: Shared = {
      account,
      key,
      watch: Promise.resolve(""),
      result: null,
      subscribers: new Set(),
    };
    shared.watch = this.listen()
      .then(() => this.bridge.watch(account, query))
      .then(
        (watched) => {
          const at = `${account}/${watched.id}`;
          this.byId.set(at, shared);
          const sooner = this.early.get(at);
          this.early.delete(at);
          deliver(shared, sooner ?? watched.result);
          return watched.id;
        },
        (error: unknown) => {
          // A later subscriber tries again.
          if (this.byKey.get(key) === shared) this.byKey.delete(key);
          throw error;
        },
      );
    this.byKey.set(key, shared);
    return shared;
  }

  /**
   * Calls `onResult` with the query's result as soon as it is known, and with each new one,
   * until the returned function is called. `onError` hears if the query cannot start.
   */
  subscribe(
    account: string,
    query: LiveQuery,
    onResult: (result: LiveResult) => void,
    onError: (error: unknown) => void = () => {},
  ): () => void {
    const key = `${account}/${JSON.stringify(query)}`;
    const shared = this.byKey.get(key) ?? this.start(account, query, key);
    shared.subscribers.add(onResult);
    if (shared.result !== null) onResult(shared.result);
    shared.watch.catch((error: unknown) => {
      if (shared.subscribers.delete(onResult)) onError(error);
    });
    let stopped = false;
    return () => {
      if (stopped) return;
      stopped = true;
      shared.subscribers.delete(onResult);
      // The last subscriber gone, the watch is kept to the end of the task: a screen that
      // takes the query over in the same update, as one gone back to takes over its list from
      // the screen it was under, then has its result at once, not after a watch of its own.
      // Started again from nothing, the screen showed what it had before and then flashed to
      // the result (Aaron, 2026-11-27).
      queueMicrotask(() => this.drop(account, key, shared));
    };
  }

  /** Unwatches a query nobody subscribes to any more. */
  private drop(account: string, key: string, shared: Shared): void {
    if (shared.subscribers.size > 0) return;
    if (this.byKey.get(key) === shared) this.byKey.delete(key);
    shared.watch.then(
      (id) => {
        const at = `${account}/${id}`;
        // The account may have gone, and its watches with it.
        if (this.byId.get(at) !== shared) return;
        this.byId.delete(at);
        this.bridge.unwatch(account, id).catch(() => {});
      },
      () => {},
    );
  }
}

function deliver(shared: Shared, result: LiveResult): void {
  shared.result = result;
  for (const subscriber of shared.subscribers) subscriber(result);
}
