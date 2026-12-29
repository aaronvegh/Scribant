/**
 * Where Mail is, written so another page can go there (decision 0128): in two columns the
 * detail column's page follows the main page by it, and the main page follows the detail's.
 */

import type { MailPlace } from "@scribant/ui";

/** Where Mail is, as one page tells another (decision 0128). */
export interface MailLocation {
  readonly place: MailPlace | null;
  readonly quarantine: boolean;
  readonly browsing: boolean;
  readonly selection: readonly string[];
}

/** The most conversations a location carries as chosen: more than a list chooses at once. */
const MOST_CHOSEN = 500;

/** A location another page wrote, or `null` if it is not one. */
export function mailLocation(text: string): MailLocation | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const where = value as { place?: unknown; quarantine?: unknown; browsing?: unknown; selection?: unknown };
  const place = where.place === null ? null : isPlace(where.place) ? (where.place as MailPlace) : undefined;
  const selection = where.selection;
  if (place === undefined || typeof where.quarantine !== "boolean" || typeof where.browsing !== "boolean") return null;
  if (!Array.isArray(selection) || selection.length > MOST_CHOSEN || !selection.every((id) => typeof id === "string")) return null;
  return { place, quarantine: where.quarantine, browsing: where.browsing, selection: selection as string[] };
}

/** Whether `value` is a place Mail shows, as remembered or as another page wrote it. */
export function isPlace(value: unknown): value is MailPlace | null {
  if (value === null) return true;
  if (typeof value !== "object") return false;
  const place = value as { kind?: unknown; mailbox?: unknown; folder?: { kind?: unknown } };
  return place.kind === "drafts" || (place.kind === "mailbox" && typeof place.mailbox === "string" && typeof place.folder?.kind === "string");
}
