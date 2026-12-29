/**
 * The quick switcher (spec 8.6, decision 0078): what ⌘K or the Ask box opens, in a popover under
 * the Ask box. As the person types it lists what matches, from the core's switcher: their
 * conversations, spaces and mailboxes, people, saved searches, then titles the server finds.
 * With nothing typed it lists their recent searches. Its last row always searches everything,
 * in the Search column.
 *
 * Focus stays in the field: the arrow keys move through the list and Return opens the row
 * marked. Until a row is marked, the first row shown is the default, marked as one, and Return
 * opens it: the top match, as Spotlight opens its top hit, or, while matches are still on their
 * way, the search of everything. Escape clears the words, then closes.
 */

import { Bookmark, Boxes, File, Hash, History, Inbox, Mail, MessageSquare, Search } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Autocomplete, Dialog, Header, ListBox, ListBoxItem, ListBoxSection } from "react-aria-components";

import { Avatar } from "../avatar/Avatar.tsx";
import { useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Spinner } from "../progress/Progress.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import { describeQuery } from "../search/SearchSidebar.tsx";
import type { SearchQuery } from "../search/types.ts";
import { SEARCH_ALL, switcherRow, switcherRows, type SwitcherIcon, type SwitcherItem, type SwitcherRow } from "./rows.ts";

import "./quick-switcher.css";

export type { SwitcherItem, SwitcherKind } from "./rows.ts";

export interface QuickSwitcherProps {
  readonly text: string;
  readonly onText: (text: string) => void;
  /** What matches `text`; null while it is asked for. */
  readonly items: readonly SwitcherItem[] | null;
  /** Recent searches, newest first, shown while nothing is typed. */
  readonly recent: readonly SearchQuery[];
  /** Where a match is, as the person knows it: "Design", "#platform-dev". */
  readonly placeOf: (item: SwitcherItem) => string | null;
  /** A place's name by id, for the recent searches' words. */
  readonly placeName: (id: string) => string | null;
  readonly onOpen: (item: SwitcherItem) => void;
  readonly onRecent: (query: SearchQuery) => void;
  /** Searches everything for `text` in the Search column. */
  readonly onSearch: (text: string) => void;
}

const ICONS: Readonly<Record<Exclude<SwitcherIcon, "person">, LucideIcon>> = {
  recent: History,
  search: Search,
  savedSearch: Bookmark,
  space: Boxes,
  channel: Hash,
  direct: MessageSquare,
  message: MessageSquare,
  mailbox: Inbox,
  mail: Mail,
  file: File,
};

export function QuickSwitcher({ text, onText, items, recent, placeOf, placeName, onOpen, onRecent, onSearch }: QuickSwitcherProps): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const rows = switcherRows({ text, items, recent, placeOf, describe: (query) => describeQuery(query, t, placeName, (who) => person(who).name), t });
  const first = rows.first;
  const act = (key: string): void => {
    const row = switcherRow(rows, key);
    if (row === undefined) return;
    if (row.kind === "all") onSearch(row.text);
    else if (row.kind === "recent") onRecent(row.query);
    else onOpen(row.item);
  };
  const icon = (row: SwitcherRow): ReactNode => {
    if (row.kind === "item" && row.icon === "person") return <Avatar name={row.item.name} color={person(row.item.id).color} size="small" decorative />;
    const Icon = ICONS[row.icon === "person" ? "file" : row.icon];
    return <Icon className="cl-switcher-icon" aria-hidden="true" />;
  };

  return (
    <Dialog className="cl-switcher" aria-label={t("switcher")}>
      <Autocomplete inputValue={text} onInputChange={onText} disableAutoFocusFirst>
        <SearchField
          label={t("switcher-field")}
          hideLabel
          placeholder={t("switcher-placeholder")}
          autoFocus
          onKeyDown={(event) => {
            // With no row marked, Return opens the default; with one, the list opens it.
            if (event.key === "Enter" && !(event.target as HTMLElement).hasAttribute("aria-activedescendant")) {
              act(first);
            } else {
              event.continuePropagation();
            }
          }}
        />
        <ListBox
          className="cl-switcher-list"
          aria-label={t("switcher-matches")}
          onAction={(key) => act(String(key))}
        >
          {rows.sections.map((section) => (
            <ListBoxSection key={section.rows[0]?.key ?? SEARCH_ALL} id={`section:${section.rows[0]?.key ?? SEARCH_ALL}`} className="cl-switcher-section">
              {section.heading !== null && <Header className="cl-switcher-heading">{section.heading}</Header>}
              {section.rows.map((row) => (
                <ListBoxItem
                  key={row.key}
                  id={row.key}
                  textValue={row.place === null ? row.title : `${row.title}, ${row.place}`}
                  className={row.kind === "all" ? "cl-switcher-row cl-switcher-all" : "cl-switcher-row"}
                  data-default={first === row.key || undefined}
                >
                  {icon(row)}
                  <span className="cl-switcher-name">{row.title}</span>
                  {row.place !== null && <span className="cl-switcher-place">{row.place}</span>}
                  {row.kind === "all" && rows.finding && <Spinner aria-label={t("switcher-finding")} />}
                </ListBoxItem>
              ))}
            </ListBoxSection>
          ))}
        </ListBox>
      </Autocomplete>
    </Dialog>
  );
}
