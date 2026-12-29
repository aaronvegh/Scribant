/**
 * Where Issues is, written so another page can go there (decision 0128): the list, the place in
 * it (a view, a milestone), the issue chosen, and whether the places are being browsed.
 */

export interface IssuesLocation {
  readonly list: string;
  readonly place: string;
  readonly chosen: string | null;
  readonly browsing: boolean;
}

/** Text as a location carries it: ids and a place's key, all far shorter than this. */
const text = (value: unknown): value is string => typeof value === "string" && value.length <= 256;

/** A location another page wrote, or `null` if it is not one. */
export function issuesLocation(written: string): IssuesLocation | null {
  let value: unknown;
  try {
    value = JSON.parse(written);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const where = value as { list?: unknown; place?: unknown; chosen?: unknown; browsing?: unknown };
  if (!text(where.list) || !text(where.place) || !(where.chosen === null || text(where.chosen)) || typeof where.browsing !== "boolean") return null;
  return { list: where.list, place: where.place, chosen: where.chosen, browsing: where.browsing };
}
