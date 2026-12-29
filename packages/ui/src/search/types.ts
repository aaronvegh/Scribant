/**
 * Search's data as its components take it: the shapes of `@scribant/bridge`'s search views
 * (decision 0035), which the app passes straight through, written here so that the component
 * library does not depend on the bridge.
 */

export type SearchOrder = "relevance" | "newest";

/** What to search for. Every filter is optional; together they narrow the results. */
export interface SearchQuery {
  /** Words, all of which must match a title or text; the last may be the start of a word. */
  readonly text: string;
  /** Only these types, if any. */
  readonly types: readonly string[];
  /** Only below this object, such as a space or channel. */
  readonly within: string | null;
  /** Only made by this person. */
  readonly author: string | null;
  /** Only changed at or after this moment, in RFC 3339. */
  readonly modifiedFrom: string | null;
  /** Only changed before this moment, in RFC 3339. */
  readonly modifiedTo: string | null;
  readonly hasAttachment: boolean;
  /** Only in one of these lifecycle states, if any. */
  readonly states: readonly string[];
  readonly includeTrashed: boolean;
  readonly order: SearchOrder;
}

export interface SnippetSegment {
  readonly text: string;
  /** Whether it matched the search. */
  readonly highlighted: boolean;
}

/** One result: something the person can view, as it is now on the server. */
export interface SearchHit {
  readonly id: string;
  readonly typeName: string;
  readonly parent: string | null;
  /** Its ancestors, from the org root down. */
  readonly path: readonly string[];
  readonly title: string | null;
  readonly snippet: readonly SnippetSegment[];
  /** `live` or `trashed`. */
  readonly state: string;
  readonly lifecycleState: string | null;
  readonly createdBy: string;
  readonly modifiedAt: string;
  readonly modifiedBy: string;
}

/** A search the person saved, by name. */
export interface SavedSearch {
  readonly id: string;
  readonly name: string;
  readonly query: SearchQuery;
  /** Not final on the server yet. */
  readonly pending: boolean;
}

/** A place to search within: a space, a channel, a conversation or a mailbox. */
export interface SearchPlace {
  readonly id: string;
  /** As the person knows it: "Design", "#platform-dev", "Maya Chen", "support@". */
  readonly name: string;
}

/** The type names search knows, as `typeName` gives them (spec 4.3). */
export const SEARCH_TYPES = {
  space: "coldline.space",
  channel: "coldline.chat.channel",
  direct: "coldline.chat.direct",
  message: "coldline.chat.message",
  mailbox: "coldline.mail.mailbox",
  mail: "coldline.mail.item",
  file: "coldline.files.file",
  folder: "coldline.files.folder",
  document: "coldline.docs.document",
  issueList: "coldline.issues.list",
  issue: "coldline.issues.issue",
  issueComment: "coldline.issues.comment",
} as const;

/** A search with nothing in it. */
export function emptyQuery(): SearchQuery {
  return {
    text: "",
    types: [],
    within: null,
    author: null,
    modifiedFrom: null,
    modifiedTo: null,
    hasAttachment: false,
    states: [],
    includeTrashed: false,
    order: "relevance",
  };
}

/** Whether a search asks for anything: words, or a filter. The order is not a filter. */
export function isEmptyQuery(query: SearchQuery): boolean {
  return query.text.trim() === "" && !filtered(query);
}

/** Whether any filter is set. */
export function filtered(query: SearchQuery): boolean {
  return (
    query.types.length > 0 ||
    query.within !== null ||
    query.author !== null ||
    query.modifiedFrom !== null ||
    query.modifiedTo !== null ||
    query.hasAttachment ||
    query.states.length > 0 ||
    query.includeTrashed
  );
}
