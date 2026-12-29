import { useCallback, useEffect, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { UpdateChannel, UpdatesView } from "@scribant/bridge";
import type { Message } from "@scribant/ui";

import { describe } from "./errors.ts";

export interface UpdatesState {
  /** The updater as the app last said, or null until it has. */
  readonly view: UpdatesView | null;
  /** Takes releases from another channel; shown at once, and back if the core cannot keep it. */
  readonly choose: (channel: UpdateChannel) => void;
  readonly check: () => void;
  readonly restart: () => void;
  /** Why the last request failed, until dismissed. */
  readonly failure: Message | null;
  readonly dismiss: () => void;
}

/** The updater (decision 0050), following its `updates` event. */
export function useUpdates(): UpdatesState {
  const [view, setView] = useState<UpdatesView | null>(null);
  const [failure, setFailure] = useState<Message | null>(null);
  const failed = useCallback((error: unknown) => setFailure(describe(error)), []);

  useEffect(() => {
    let live = true;
    const stop = bridge.onUpdates((next) => setView(next));
    bridge
      .updates()
      .then((next) => {
        if (live) {
          setView(next);
        }
      })
      .catch(failed);
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten());
    };
  }, [failed]);

  const choose = useCallback(
    (channel: UpdateChannel): void => {
      const before = view;
      if (before === null) {
        return;
      }
      setView({ ...before, channel });
      bridge.setUpdateChannel(channel).catch((error: unknown) => {
        setView(before);
        failed(error);
      });
    },
    [view, failed],
  );

  return {
    view,
    choose,
    check: () => void bridge.checkForUpdates().catch(failed),
    restart: () => void bridge.installUpdate().catch(failed),
    failure,
    dismiss: () => setFailure(null),
  };
}
