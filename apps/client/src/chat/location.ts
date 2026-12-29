/**
 * Where Chat is, written so another page can go there (decision 0128): the conversation chosen,
 * whether it is open over the conversations, and the thread open in it.
 */

export interface ChatLocation {
  readonly selected: string | null;
  readonly opened: boolean;
  readonly thread: string | null;
}

/** An id as a location carries one: an object's, which is far shorter than this. */
const id = (value: unknown): value is string | null => value === null || (typeof value === "string" && value.length <= 128);

/** A location another page wrote, or `null` if it is not one. */
export function chatLocation(text: string): ChatLocation | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const where = value as { selected?: unknown; opened?: unknown; thread?: unknown };
  if (!id(where.selected) || typeof where.opened !== "boolean" || !id(where.thread)) return null;
  return { selected: where.selected, opened: where.opened, thread: where.thread };
}
