/**
 * The page's watches of containers' presence (spec 5.8). The core holds one watch for a
 * container, not one for each asker, and the bridge's calls are not taken in the order they are
 * made. So the watches are counted here, and each container's calls are made one after another:
 * a watch let go and taken again at once, as when the list of conversations changes order, stays
 * a watch. Left to cross, the unwatch could land last, and the container then showed nobody
 * online or typing, and took no typing signal.
 */

/** What the watches ask of the bridge. */
export interface PresenceBridge {
  watchPresence(account: string, container: string): Promise<unknown>;
  unwatchPresence(account: string, container: string): Promise<unknown>;
}

interface Watch {
  count: number;
  /** What the core was last asked for. */
  watching: boolean;
  /** The calls made so far, in order. */
  settled: Promise<void>;
}

export class PresenceWatches {
  private readonly held = new Map<string, Watch>();
  private readonly bridge: PresenceBridge;

  constructor(bridge: PresenceBridge) {
    this.bridge = bridge;
  }

  /**
   * Watches `container`'s presence until `release` is called. `watched` settles once the core
   * has been asked, or need not be.
   */
  watch(account: string, container: string): { readonly watched: Promise<void>; readonly release: () => void } {
    const key = `${account}\n${container}`;
    let watch = this.held.get(key);
    if (watch === undefined) {
      watch = { count: 0, watching: false, settled: Promise.resolve() };
      this.held.set(key, watch);
    }
    const mine = watch;
    mine.count += 1;
    let released = false;
    return {
      watched: this.settle(key, mine, account, container),
      release: () => {
        if (released) return;
        released = true;
        mine.count -= 1;
        void this.settle(key, mine, account, container);
      },
    };
  }

  /** Asks the core for what the count says, after the calls before it. */
  private settle(key: string, watch: Watch, account: string, container: string): Promise<void> {
    watch.settled = watch.settled.then(async () => {
      const wanted = watch.count > 0;
      if (wanted !== watch.watching) {
        watch.watching = wanted;
        try {
          await (wanted ? this.bridge.watchPresence(account, container) : this.bridge.unwatchPresence(account, container));
        } catch (error: unknown) {
          // Refused, as for a container the user can no longer view: not watched.
          watch.watching = false;
          console.debug("watching presence", error);
        }
      }
      if (watch.count === 0 && !watch.watching && this.held.get(key) === watch) this.held.delete(key);
    });
    return watch.settled;
  }
}
