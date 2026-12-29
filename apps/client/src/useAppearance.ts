import { useCallback, useEffect, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { AppearanceView } from "@scribant/bridge";
import type { Message, Scheme } from "@scribant/ui";

import { apply, cache, cached, darkScheme, systemScheme } from "./appearance.ts";
import { describe } from "./errors.ts";

export interface AppearanceState {
  readonly choice: AppearanceView;
  /** The system's light or dark setting now. */
  readonly system: Scheme;
  /** Saves a new choice; it shows at once, and goes back if the core cannot keep it. */
  readonly change: (next: AppearanceView) => void;
  /** Why the last change was not kept, until dismissed. */
  readonly failure: Message | null;
  readonly dismiss: () => void;
}

/**
 * How the app looks, in this window (decision 0046): the choice the core keeps, following its
 * changes from any window, and the system's light or dark setting, put on the document.
 */
export function useAppearance(): AppearanceState {
  const [choice, setChoice] = useState<AppearanceView>(cached);
  const [system, setSystem] = useState<Scheme>(systemScheme);
  const [failure, setFailure] = useState<Message | null>(null);

  const load = useCallback(() => {
    bridge
      .appearance()
      .then(setChoice)
      .catch((error: unknown) => setFailure(describe(error)));
  }, []);

  useEffect(() => {
    load();
    const stop = bridge.onChange((change) => {
      if (change.kind === "appearance") {
        load();
      }
    });
    const media = darkScheme();
    const follow = (): void => setSystem(media.matches ? "dark" : "light");
    media.addEventListener("change", follow);
    return () => {
      void stop.then((unlisten) => unlisten());
      media.removeEventListener("change", follow);
    };
  }, [load]);

  useEffect(() => {
    apply(choice, system);
    cache(choice);
  }, [choice, system]);

  const change = useCallback(
    (next: AppearanceView): void => {
      const before = choice;
      setChoice(next);
      bridge.setAppearance(next).catch((error: unknown) => {
        setChoice(before);
        setFailure(describe(error));
      });
    },
    [choice],
  );

  return { choice, system, change, failure, dismiss: () => setFailure(null) };
}
