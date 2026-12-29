/**
 * Where Search is, written so another page can go there (decision 0128): what is searched for,
 * and whether its results are pushed over it (decision 0139).
 */

import type { SearchQuery } from "@scribant/ui";

export interface SearchLocation {
  readonly query: SearchQuery;
  readonly results: boolean;
}

/** The most text a location carries in one field: far more than words a person types. */
const MOST = 1024;

const text = (value: unknown): value is string => typeof value === "string" && value.length <= MOST;
const maybe = (value: unknown): value is string | null => value === null || text(value);
const texts = (value: unknown): value is string[] => Array.isArray(value) && value.length <= 32 && value.every(text);

/** The query a location carries, or `null` if it is not one. */
function queryOf(value: unknown): SearchQuery | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const q = value as Record<string, unknown>;
  if (
    !text(q.text) ||
    !texts(q.types) ||
    !maybe(q.within) ||
    !maybe(q.author) ||
    !maybe(q.modifiedFrom) ||
    !maybe(q.modifiedTo) ||
    typeof q.hasAttachment !== "boolean" ||
    !texts(q.states) ||
    typeof q.includeTrashed !== "boolean" ||
    (q.order !== "relevance" && q.order !== "newest")
  ) {
    return null;
  }
  return {
    text: q.text,
    types: q.types,
    within: q.within,
    author: q.author,
    modifiedFrom: q.modifiedFrom,
    modifiedTo: q.modifiedTo,
    hasAttachment: q.hasAttachment,
    states: q.states,
    includeTrashed: q.includeTrashed,
    order: q.order,
  };
}

/** A location another page wrote, or `null` if it is not one. */
export function searchLocation(written: string): SearchLocation | null {
  let value: unknown;
  try {
    value = JSON.parse(written);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const where = value as { query?: unknown; results?: unknown };
  const query = queryOf(where.query);
  if (query === null || typeof where.results !== "boolean") return null;
  return { query, results: where.results };
}

/** Where Search is, written for `searchLocation` to read. */
export function writeSearchLocation(location: SearchLocation): string {
  return JSON.stringify({ query: location.query, results: location.results });
}
