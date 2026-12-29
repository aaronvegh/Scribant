/**
 * Where Docs is, written so another page can go there (decision 0128): the place shown, the
 * item chosen in it, whether that item is being viewed, the document open, whether what is
 * known of it is shown over it, whether changes to it are suggested, whether the places are
 * being browsed, and the places gone into to reach the one shown.
 */

import type { DocsPlaceShown } from "@scribant/ui";

export interface DocsLocation {
  readonly place: DocsPlaceShown;
  readonly chosen: string | null;
  readonly viewing: boolean;
  readonly open: string | null;
  /** Whether the open document's details are shown over it, on iOS (decision 0130). */
  readonly info: boolean;
  /**
   * Whether changes to the open document are suggested: the bar the list's page describes says
   * so, while the detail column's page edits it (decision 0149).
   */
  readonly suggesting: boolean;
  readonly browsing: boolean;
  /** On iOS, the places gone into, each a screen of the stack: a list's kind or a folder's id (decision 0130). */
  readonly trail: readonly string[];
}

/** As many places as a trail may hold: deeper than anyone nests folders. */
const MAX_TRAIL = 64;

/** An id as a location carries one: an object's, which is far shorter than this. */
const id = (value: unknown): value is string | null => value === null || (typeof value === "string" && value.length <= 128);

/** Whether `value` is a place Docs shows, as remembered or as another page wrote it. */
export function isPlace(value: unknown): value is DocsPlaceShown {
  if (typeof value !== "object" || value === null || !("kind" in value)) return false;
  const kind = (value as { kind: unknown }).kind;
  if (kind === "folder") return typeof (value as { id?: unknown }).id === "string";
  return kind === "recent" || kind === "starred" || kind === "shared" || kind === "mine";
}

/** A location another page wrote, or `null` if it is not one. */
export function docsLocation(text: string): DocsLocation | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const where = value as { place?: unknown; chosen?: unknown; viewing?: unknown; open?: unknown; info?: unknown; suggesting?: unknown; browsing?: unknown; trail?: unknown };
  if (!isPlace(where.place) || !id(where.chosen) || typeof where.viewing !== "boolean" || !id(where.open) || typeof where.info !== "boolean" || typeof where.suggesting !== "boolean" || typeof where.browsing !== "boolean") return null;
  const trail = where.trail;
  if (!Array.isArray(trail) || trail.length > MAX_TRAIL || !trail.every((key) => typeof key === "string" && id(key))) return null;
  return { place: where.place, chosen: where.chosen, viewing: where.viewing, open: where.open, info: where.info, suggesting: where.suggesting, browsing: where.browsing, trail: trail as string[] };
}
