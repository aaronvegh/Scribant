/**
 * A search result opened on iOS, pushed over Search's results as iOS's own apps push one (Aaron,
 * 2026-12-03): the screens of the app that shows it, from the first of its task's, stand over
 * the results in Search's stack, so the bar's back button returns to them. The app itself does
 * the showing; Search lends it a place. In two columns the location carries both, for the other
 * page to follow (decision 0128).
 */

import { createElement, Fragment } from "react";
import type { AppLevel, AppLevels } from "@scribant/ui";

/** Search's location with a result shown over it, as `go` reads it back. */
export interface ResultLocation {
  /** Search's own location. */
  readonly search: string;
  /** The app that shows the result. */
  readonly app: string;
  /** That app's location, at the result. */
  readonly at: string;
}

/** A location with a result over Search's, or null for one of Search's own. */
export function resultLocation(location: string): ResultLocation | null {
  try {
    const parsed: unknown = JSON.parse(location);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return null;
    const fields = parsed as Record<string, unknown>;
    const { search, app, at } = fields;
    return typeof search === "string" && typeof app === "string" && typeof at === "string" && Object.keys(fields).length === 3 ? { search, app, at } : null;
  } catch {
    return null;
  }
}

/** Where a task begins among an app's levels: what is opened, not where it is found. */
function taskStart(levels: readonly AppLevel[]): number {
  return levels.findIndex((level) => level.task === true);
}

/**
 * Search's `levels`, with the result `app` shows pushed over them while it shows one. `levelsOf`
 * gives each app's levels; `lend` changes which app shows a result over Search, as `go` and going
 * back do.
 */
export function resultOver(levels: AppLevels, app: string | null, levelsOf: (app: string) => AppLevels | undefined, lend: (app: string | null) => void): AppLevels {
  const target = app === null ? undefined : levelsOf(app);
  const start = target === undefined ? -1 : taskStart(target.levels);
  const own = levels.levels.length;
  const shown = app !== null && target !== undefined && start !== -1;
  const { go, location } = levels;
  // Going back from the result leaves its app where it was found, and Search with its results.
  const close = (): void => {
    if (target !== undefined && start !== -1) target.back(start, false);
    lend(null);
  };
  return {
    ...levels,
    levels: shown ? [...levels.levels, ...target.levels.slice(start)] : levels.levels,
    ...(shown ? { around: createElement(Fragment, null, levels.around, target.around) } : {}),
    ...(location === undefined ? {} : { location: shown && target.location !== undefined ? JSON.stringify({ search: location, app, at: target.location } satisfies ResultLocation) : location }),
    ...(go === undefined
      ? {}
      : {
          go: (to: string) => {
            const result = resultLocation(to);
            if (result === null) {
              if (app !== null) lend(null);
              go(to);
              return;
            }
            lend(result.app);
            go(result.search);
            levelsOf(result.app)?.go?.(result.at);
          },
        }),
    back: (depth, keepsChosen) => {
      if (shown && depth > own) {
        // Back within the result's own screens: its app goes back among them.
        target.back(depth - own + start, keepsChosen);
        return;
      }
      // The result is what is chosen: going back in the list's column keeps it beside.
      if (shown && !keepsChosen) close();
      if (depth < own) levels.back(depth, keepsChosen);
    },
  };
}
