/**
 * The quick switcher's rows (decision 0078), as one list for whoever draws them: the page's own
 * switcher, and on iOS the system's search field and list (decision 0135). With nothing typed,
 * the recent searches; with words, what matches them; and last, always, the search of
 * everything, or Open Search. The first row is the default, which Return opens until the person
 * marks another: the top match, as Spotlight opens its top hit, or, while matches are still on
 * their way, the search of everything.
 */

import type { Translate } from "../l10n/Strings.tsx";
import { SEARCH_TYPES, type SearchQuery } from "../search/types.ts";

/** What a switcher row opens (decision 0035). */
export type SwitcherKind = "container" | "person" | "savedSearch" | "object";

/** One of the switcher's matches, as `@scribant/bridge` gives it. */
export interface SwitcherItem {
  readonly kind: SwitcherKind;
  /** The id of the container, person, saved search or object. */
  readonly id: string;
  readonly name: string;
  /** For containers and objects, their type. */
  readonly typeName: string | null;
  readonly parent: string | null;
}

/** What a row is, for the picture beside it. */
export type SwitcherIcon = "recent" | "search" | "savedSearch" | "person" | "space" | "channel" | "direct" | "message" | "mailbox" | "mail" | "file";

/** One row, and what choosing it does. */
export type SwitcherRow = {
  /** Unique among the rows. */
  readonly key: string;
  readonly title: string;
  /** Where it is, as the person knows it: "Design", "#platform-dev". */
  readonly place: string | null;
  readonly icon: SwitcherIcon;
} & ({ readonly kind: "recent"; readonly query: SearchQuery } | { readonly kind: "item"; readonly item: SwitcherItem } | { readonly kind: "all"; readonly text: string });

export interface SwitcherSection {
  /** A heading over the rows, or none. */
  readonly heading: string | null;
  readonly rows: readonly SwitcherRow[];
}

export interface SwitcherRows {
  readonly sections: readonly SwitcherSection[];
  /** The default row's key. */
  readonly first: string;
  /** Whether matches for the words are still on their way. */
  readonly finding: boolean;
}

export interface SwitcherRowsInput {
  readonly text: string;
  /** What matches `text`; null while it is asked for. */
  readonly items: readonly SwitcherItem[] | null;
  /** Recent searches, newest first, shown while nothing is typed. */
  readonly recent: readonly SearchQuery[];
  readonly placeOf: (item: SwitcherItem) => string | null;
  /** A recent search in words: `describeQuery`'s. */
  readonly describe: (query: SearchQuery) => string;
  readonly t: Translate;
}

/** The key of the last row, which searches everything. */
export const SEARCH_ALL = "search-all";

const TYPE_ICONS: Readonly<Record<string, SwitcherIcon>> = {
  [SEARCH_TYPES.space]: "space",
  [SEARCH_TYPES.channel]: "channel",
  [SEARCH_TYPES.direct]: "direct",
  [SEARCH_TYPES.message]: "message",
  [SEARCH_TYPES.mailbox]: "mailbox",
  [SEARCH_TYPES.mail]: "mail",
  [SEARCH_TYPES.file]: "file",
};

function iconOf(item: SwitcherItem): SwitcherIcon {
  if (item.kind === "person") return "person";
  if (item.kind === "savedSearch") return "savedSearch";
  return (item.typeName === null ? undefined : TYPE_ICONS[item.typeName]) ?? "file";
}

/** A match's name as the person reads it: a channel's with its #. */
export function itemName(item: SwitcherItem): string {
  return item.typeName === SEARCH_TYPES.channel ? `#${item.name}` : item.name;
}

export function switcherRows({ text, items, recent, placeOf, describe, t }: SwitcherRowsInput): SwitcherRows {
  const words = text.trim();
  const typed = words !== "";
  const sections: SwitcherSection[] = [];
  if (!typed && recent.length > 0) {
    sections.push({
      heading: t("switcher-recent"),
      // Recent searches have no ids; the list is newest first and replaced whole.
      rows: recent.map((query, i) => ({ key: `recent:${String(i)}`, title: describe(query), place: null, icon: "recent", kind: "recent", query })),
    });
  }
  const shown = typed ? (items ?? []) : [];
  if (shown.length > 0) {
    sections.push({
      heading: null,
      rows: shown.map((item) => ({ key: `${item.kind}:${item.id}`, title: itemName(item), place: placeOf(item), icon: iconOf(item), kind: "item", item })),
    });
  }
  sections.push({
    heading: null,
    rows: [{ key: SEARCH_ALL, title: typed ? t("switcher-search-all", { text: words }) : t("switcher-open-search"), place: null, icon: "search", kind: "all", text: words }],
  });
  return { sections, first: sections[0]?.rows[0]?.key ?? SEARCH_ALL, finding: typed && items === null };
}

/** The switcher's field: its name, and what it says while empty. */
export function switcherField(t: Translate): { readonly label: string; readonly placeholder: string } {
  return { label: t("switcher-field"), placeholder: t("switcher-placeholder") };
}

/** The row with `key`, if there is one. */
export function switcherRow(rows: SwitcherRows, key: string): SwitcherRow | undefined {
  for (const section of rows.sections) {
    const row = section.rows.find((r) => r.key === key);
    if (row !== undefined) return row;
  }
  return undefined;
}
