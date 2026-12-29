/**
 * The Search column's results (decision 0078): what matches, by relevance or newest first, 50 to
 * a page, each with where it is, when it last changed and the words around what matched.
 * Opening one, by click or Return, brings forward the app that shows it.
 *
 * A message is shown by who wrote it, mail by its subject, anything else by its name. A result
 * in the trash, or an archived channel, says so. Search asks the server, so it says when the
 * device is offline, and when nothing has been asked yet.
 */

import { Boxes, Bug, File, FileText, Folder, Hash, Inbox, ListChecks, Mail, MessageSquare, Search } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { GridList, GridListItem } from "react-aria-components";

import { Badge } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { useStrings, type Translate } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { Spinner } from "../progress/Progress.tsx";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { SEARCH_TYPES, type SearchHit, type SearchOrder } from "./types.ts";

import "./search.css";

export interface SearchResultsProps {
  /** The results so far; null while the first page is asked for. */
  readonly hits: readonly SearchHit[] | null;
  /** Whether anything has been asked: words, or a filter. */
  readonly asked: boolean;
  /** Why the search failed, in words, if it did. */
  readonly error: string | null;
  readonly order: SearchOrder;
  readonly onOrder: (order: SearchOrder) => void;
  /** Whether there is a page after these, and asks for it. */
  readonly more: boolean;
  readonly onMore: () => void;
  readonly loadingMore: boolean;
  /** Where a result is, as the person knows it: "#platform-dev", "Inbox". */
  readonly placeOf: (hit: SearchHit) => string | null;
  /** The result opened last, shown chosen. */
  readonly selected: string | null;
  readonly onOpen: (hit: SearchHit) => void;
}

const ICONS: Readonly<Record<string, LucideIcon>> = {
  [SEARCH_TYPES.message]: MessageSquare,
  [SEARCH_TYPES.mail]: Mail,
  [SEARCH_TYPES.channel]: Hash,
  [SEARCH_TYPES.direct]: MessageSquare,
  [SEARCH_TYPES.file]: File,
  [SEARCH_TYPES.space]: Boxes,
  [SEARCH_TYPES.mailbox]: Inbox,
  [SEARCH_TYPES.folder]: Folder,
  [SEARCH_TYPES.document]: FileText,
  [SEARCH_TYPES.issueList]: ListChecks,
  [SEARCH_TYPES.issue]: Bug,
  [SEARCH_TYPES.issueComment]: MessageSquare,
};

/** A result's name: who wrote a message, mail's subject, a channel's "#name", else its title. */
export function hitName(hit: SearchHit, t: Translate, person: (id: string) => { readonly name: string }): string {
  if (hit.typeName === SEARCH_TYPES.message) return person(hit.createdBy).name;
  if (hit.typeName === SEARCH_TYPES.channel && hit.title !== null) return `#${hit.title}`;
  if (hit.typeName === SEARCH_TYPES.mail && (hit.title ?? "") === "") return t("mail-no-subject");
  return hit.title ?? t("search-untitled");
}

export function SearchResults({ hits, asked, error, order, onOrder, more, onMore, loadingMore, placeOf, selected, onOpen }: SearchResultsProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());

  const body = (): ReactNode => {
    if (error !== null) return <p className="cl-search-note">{error}</p>;
    if (!asked) {
      return (
        <div className="cl-search-note">
          <Search className="cl-search-note-icon" aria-hidden="true" />
          <p>{t("search-ask")}</p>
        </div>
      );
    }
    if (hits === null) {
      return (
        <div className="cl-search-note">
          <Spinner aria-label={t("search-searching")} />
        </div>
      );
    }
    return (
      <GridList
        className="cl-search-hits"
        aria-label={t("search-results")}
        selectionMode="single"
        selectionBehavior="replace"
        selectedKeys={selected === null ? [] : [selected]}
        onAction={(key) => {
          const hit = hits.find((h) => h.id === key);
          if (hit !== undefined) onOpen(hit);
        }}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          const hit = hits.find((h) => h.id === key);
          if (hit !== undefined && hit.id !== selected) onOpen(hit);
        }}
        renderEmptyState={() => <p className="cl-search-note">{t("search-nothing")}</p>}
      >
        {hits.map((hit) => {
          const name = hitName(hit, t, person);
          const place = placeOf(hit);
          const at = new Date(hit.modifiedAt);
          const Icon = ICONS[hit.typeName] ?? File;
          const snippet = hit.snippet.map((s) => s.text).join("");
          return (
            <GridListItem
              key={hit.id}
              id={hit.id}
              textValue={[name, place, words.short(at), snippet].filter((part) => part !== null && part !== "").join(", ")}
              className="cl-search-hit"
              data-trashed={hit.state === "trashed" || undefined}
            >
              <Icon className="cl-search-hit-icon" aria-hidden="true" />
              <span className="cl-search-hit-main">
                <span className="cl-search-hit-line">
                  <span className="cl-search-hit-name">{name}</span>
                  {place !== null && <span className="cl-search-hit-place">{place}</span>}
                  <time className="cl-search-hit-time" dateTime={hit.modifiedAt}>
                    {words.short(at)}
                  </time>
                </span>
                {hit.snippet.length > 0 && (
                  <span className="cl-search-hit-snippet">
                    {hit.snippet.map((s, i) =>
                      s.highlighted ? (
                        // Segments have no ids; a snippet is replaced whole.
                        <mark key={String(i)} className="cl-search-hit-match">
                          {s.text}
                        </mark>
                      ) : (
                        <span key={String(i)}>{s.text}</span>
                      ),
                    )}
                  </span>
                )}
                {(hit.state === "trashed" || hit.lifecycleState === "archived") && (
                  <span className="cl-search-hit-marks">
                    {hit.state === "trashed" && <Badge tone="neutral">{t("search-in-trash")}</Badge>}
                    {hit.lifecycleState === "archived" && <Badge tone="neutral">{t("search-archived")}</Badge>}
                  </span>
                )}
              </span>
            </GridListItem>
          );
        })}
      </GridList>
    );
  };

  return (
    <section className="cl-search-results" aria-label={t("search-results")}>
      <div className="cl-search-results-top">
        <span className="cl-search-results-count" aria-live="polite">
          {asked && hits !== null && error === null ? t("search-count", { count: hits.length, more: more ? "yes" : "no" }) : ""}
        </span>
        <SegmentedControl
          aria-label={t("search-order")}
          options={[
            { id: "relevance", label: t("search-order-relevance") },
            { id: "newest", label: t("search-order-newest") },
          ]}
          value={order}
          onChange={(id) => onOrder(id === "newest" ? "newest" : "relevance")}
        />
      </div>
      {body()}
      {asked && hits !== null && error === null && more && (
        <div className="cl-search-more">
          <Button variant="quiet" onPress={onMore} isDisabled={loadingMore}>
            {t(loadingMore ? "search-loading-more" : "search-more")}
          </Button>
        </div>
      )}
    </section>
  );
}
