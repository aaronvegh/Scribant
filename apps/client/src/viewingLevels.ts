/**
 * An attached file shown over an app's levels on iOS (decision 0151): as a level pushed over
 * them, in the app's location for the other page of two columns (decision 0128), and gone once
 * the person goes back or anywhere else.
 */

import type { AppLevel, AppLevels } from "@scribant/ui";

/** A file shown over an app, and the app's location it was opened from. */
export interface Shown {
  readonly app: string;
  readonly file: string;
  readonly at: string;
  /** Whether the app has been where it was opened from since: once it is elsewhere, the file goes. */
  readonly arrived: boolean;
}

/** An app's location with a file shown over it, as `go` reads it back. */
export interface ViewingLocation {
  readonly viewing: string;
  readonly at: string;
}

/** A location that shows a file over the app's own, or null for one of the app's own. */
export function viewingLocation(location: string): ViewingLocation | null {
  try {
    const parsed: unknown = JSON.parse(location);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return null;
    const fields = parsed as Record<string, unknown>;
    const { viewing, at } = fields;
    return typeof viewing === "string" && typeof at === "string" && Object.keys(fields).length === 2 ? { viewing, at } : null;
  } catch {
    return null;
  }
}

/**
 * `levels`, of `app`, with the file `shown` over them while the app is where it was opened from:
 * `level` is its level. `set` changes what is shown, as `go` and going back do.
 */
export function fileOver(levels: AppLevels, app: string, shown: Shown | null, set: (shown: Shown | null) => void, level: (file: string) => AppLevel): AppLevels {
  const at = levels.location ?? "";
  const here = shown !== null && shown.app === app;
  const showing = here && shown.at === at;
  const { go, location } = levels;
  return {
    ...levels,
    ...(location === undefined ? {} : { location: showing ? JSON.stringify({ viewing: shown.file, at } satisfies ViewingLocation) : location }),
    ...(go === undefined
      ? {}
      : {
          go: (to: string) => {
            const viewing = viewingLocation(to);
            if (viewing === null) {
              if (here) set(null);
              go(to);
              return;
            }
            // Shown once the app has arrived where the other page has it.
            set({ app, file: viewing.viewing, at: viewing.at, arrived: false });
            go(viewing.at);
          },
        }),
    levels: showing ? [...levels.levels, level(shown.file)] : levels.levels,
    back: (depth, keepsChosen) => {
      // The file is one of what is chosen: going back in the list's column keeps it.
      if (showing && !keepsChosen && depth <= levels.levels.length) set(null);
      if (depth < levels.levels.length) levels.back(depth, keepsChosen);
    },
  };
}

/**
 * What is shown once the app has drawn at `now`: shown, once it has arrived where it was opened
 * from; nothing, once it has left. The same `shown` when nothing changes.
 */
export function settled(shown: Shown, now: string): Shown | null {
  if (now === shown.at) return shown.arrived ? shown : { ...shown, arrived: true };
  return shown.arrived ? null : shown;
}
