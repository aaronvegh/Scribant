/**
 * The Search column's sidebar (decision 0078): the words to search for, the filters of decision
 * 0035, the person's saved searches and their recent ones. A pane in a wide column, the column
 * title's panel in a narrow one, like Mail's mailboxes.
 *
 * The filters are what the server searches by: a kind of thing, a channel's state, a place to
 * search within, who made it, when it last changed, whether it has attachments, and whether the
 * trash is searched too. "Clear" sets them back. A saved search is chosen to run it again, and
 * deleted from its row; the search shown now is saved, under a name, with "Save Search…".
 */

import { Bookmark, BookmarkPlus, History, X } from "lucide-react";
import { useState, type ReactNode } from "react";
import { GridList, GridListItem } from "react-aria-components";

import { Button } from "../button/Button.tsx";
import { Checkbox } from "../checkbox/Checkbox.tsx";
import { useChat } from "../chat/environment.tsx";
import { ComboBox } from "../combo-box/ComboBox.tsx";
import { DateTimeField } from "../date-time-field/DateTimeField.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings, type Translate } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import { Select } from "../select/Select.tsx";
import { TextField } from "../text-field/TextField.tsx";
import { emptyQuery, filtered, SEARCH_TYPES, type SavedSearch, type SearchPlace, type SearchQuery } from "./types.ts";

import "../chat/conversation-nav.css";
import "./search.css";

/** The longest name a saved search may have (decision 0035). */
export const SAVED_SEARCH_NAME_MOST = 100;

export interface SearchSidebarProps {
  /** The search shown now. */
  readonly query: SearchQuery;
  readonly onQuery: (query: SearchQuery) => void;
  /** Return in the search field: the search is one the person meant, to keep among recent ones. */
  readonly onSubmit?: () => void;
  /**
   * A saved or recent search was chosen. On iOS its results are pushed over the search
   * (decision 0139); without it, choosing one only shows it, as `onQuery` does.
   */
  readonly onChoose?: (query: SearchQuery) => void;
  /** Whether the field takes the keys as the sidebar appears. It does unless told not to. */
  readonly focusField?: boolean;
  /** Places to search within, as the person knows them. */
  readonly places: readonly SearchPlace[];
  /** People whose things to search, by id and name. */
  readonly people: readonly { readonly id: string; readonly name: string }[];
  readonly saved: readonly SavedSearch[];
  /** Recent searches, newest first. */
  readonly recent: readonly SearchQuery[];
  /** Saves the search shown now under a name. */
  readonly onSave: (name: string) => void;
  readonly onDeleteSaved: (saved: SavedSearch) => void;
}

/** The kinds of thing to search for, each the types it means. */
const KINDS: readonly { readonly id: string; readonly types: readonly string[] }[] = [
  { id: "everything", types: [] },
  { id: "messages", types: [SEARCH_TYPES.message] },
  { id: "mail", types: [SEARCH_TYPES.mail] },
  { id: "channels", types: [SEARCH_TYPES.channel] },
  { id: "documents", types: [SEARCH_TYPES.document] },
  { id: "files", types: [SEARCH_TYPES.file] },
  { id: "issues", types: [SEARCH_TYPES.issue, SEARCH_TYPES.issueComment] },
  { id: "spaces", types: [SEARCH_TYPES.space] },
];

function kindOf(query: SearchQuery): string {
  const found = KINDS.find((k) => k.types.length === query.types.length && k.types.every((type) => query.types.includes(type)));
  return found?.id ?? "everything";
}

function kindLabel(kind: string, t: Translate): string {
  switch (kind) {
    case "messages":
      return t("search-kind-messages");
    case "mail":
      return t("search-kind-mail");
    case "channels":
      return t("search-kind-channels");
    case "documents":
      return t("search-kind-documents");
    case "files":
      return t("search-kind-files");
    case "issues":
      return t("search-kind-issues");
    case "spaces":
      return t("search-kind-spaces");
    default:
      return t("search-kind-everything");
  }
}

/** How long ago a change may have been: a time back from now, or a range chosen by hand. */
type Period = "any" | "day" | "week" | "month" | "year" | "custom";
const PERIODS: readonly Period[] = ["any", "day", "week", "month", "year", "custom"];

function periodLabel(period: Period, t: Translate): string {
  switch (period) {
    case "any":
      return t("search-changed-any");
    case "day":
      return t("search-changed-day");
    case "week":
      return t("search-changed-week");
    case "month":
      return t("search-changed-month");
    case "year":
      return t("search-changed-year");
    case "custom":
      return t("search-changed-custom");
  }
}

/** The start of a period ending now. */
function since(period: Exclude<Period, "any" | "custom">, now: Date): Date {
  const at = new Date(now);
  if (period === "day") at.setHours(0, 0, 0, 0);
  if (period === "week") at.setDate(at.getDate() - 7);
  if (period === "month") at.setMonth(at.getMonth() - 1);
  if (period === "year") at.setFullYear(at.getFullYear() - 1);
  return at;
}

/** A search in a few words, for the recent list: its words, else what it filters by. */
export function describeQuery(query: SearchQuery, t: Translate, place: (id: string) => string | null, person: (id: string) => string): string {
  const parts: string[] = [];
  if (query.text.trim() !== "") parts.push(query.text.trim());
  const kind = kindOf(query);
  if (kind !== "everything") parts.push(kindLabel(kind, t));
  if (query.within !== null) parts.push(t("search-recent-in", { place: place(query.within) ?? t("search-place-unknown") }));
  if (query.author !== null) parts.push(t("search-recent-from", { person: person(query.author) }));
  if (query.hasAttachment) parts.push(t("search-has-attachments"));
  return parts.length === 0 ? t("search-recent-filters") : parts.join(" · ");
}

export function SearchSidebar({ query, onQuery, onSubmit, onChoose, focusField = true, places, people, saved, recent, onSave, onDeleteSaved }: SearchSidebarProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const [chosenPeriod, setChosenPeriod] = useState<{ readonly period: Period; readonly from: string | null } | null>(null);
  const [saving, setSaving] = useState(false);
  // Each opening of the sheet starts from the words searched for.
  const [openings, setOpenings] = useState(0);
  const change = (patch: Partial<SearchQuery>): void => onQuery({ ...query, ...patch });
  const kind = kindOf(query);
  const placeName = (id: string): string | null => places.find((p) => p.id === id)?.name ?? null;

  // The period shown: the one chosen, while the search is still what it set; else "any" or
  // "custom", as the dates say.
  const noDates = query.modifiedFrom === null && query.modifiedTo === null;
  const period: Period =
    chosenPeriod !== null && chosenPeriod.from === query.modifiedFrom && (chosenPeriod.period === "custom" || query.modifiedTo === null)
      ? chosenPeriod.period
      : noDates
        ? "any"
        : "custom";
  const choosePeriod = (next: Period): void => {
    if (next === "any") {
      setChosenPeriod(null);
      change({ modifiedFrom: null, modifiedTo: null });
    } else if (next === "custom") {
      setChosenPeriod({ period: next, from: query.modifiedFrom });
    } else {
      const from = since(next, now()).toISOString();
      setChosenPeriod({ period: next, from });
      change({ modifiedFrom: from, modifiedTo: null });
    }
  };
  const fromDate = query.modifiedFrom === null ? null : new Date(query.modifiedFrom);
  const toDate = query.modifiedTo === null ? null : new Date(query.modifiedTo);

  // A saved search is chosen by its id; a recent one by its place in the list.
  const choose = (key: string): void => {
    const [list, at] = key.split(":");
    if (list === "saved") {
      const found = saved.find((s) => s.id === at);
      if (found !== undefined) (onChoose ?? onQuery)(found.query);
    } else if (list === "recent") {
      const found = recent[Number(at)];
      if (found !== undefined) (onChoose ?? onQuery)(found);
    }
  };

  return (
    <nav className="cl-nav cl-search-side" aria-label={t("search-side")}>
      {/* Return submits the form, not the field's own Enter: iOS's keyboard sends Return while
          it is still composing a word, as a key the field does not take (decision 0152). */}
      <form
        className="cl-search-side-top"
        role="search"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit?.();
        }}
      >
        <span className="cl-search-side-title">{t("search-title")}</span>
        <SearchField label={t("search-words")} hideLabel placeholder={t("search-words-placeholder")} value={query.text} onChange={(text) => change({ text })} autoFocus={focusField} />
      </form>
      <div className="cl-search-side-scroll">
        <section className="cl-search-filters" aria-labelledby="cl-search-filters-heading">
          <div className="cl-search-filters-head">
            <h3 id="cl-search-filters-heading" className="cl-nav-heading">
              {t("search-filters")}
            </h3>
            {filtered(query) && (
              <Button
                variant="quiet"
                onPress={() => {
                  setChosenPeriod(null);
                  onQuery({ ...emptyQuery(), text: query.text, order: query.order });
                }}
              >
                {t("search-filters-clear")}
              </Button>
            )}
          </div>
          <Select
            label={t("search-kind")}
            selectedKey={kind}
            onSelectionChange={(key) => {
              const next = KINDS.find((k) => k.id === key);
              // A state belongs to channels; it goes when they do.
              if (next !== undefined) change({ types: next.types, states: next.id === "channels" ? query.states : [] });
            }}
          >
            {KINDS.map((k) => (
              <Option key={k.id} id={k.id}>
                {kindLabel(k.id, t)}
              </Option>
            ))}
          </Select>
          {kind === "channels" && (
            <Select
              label={t("search-state")}
              selectedKey={query.states.length === 1 ? (query.states[0] ?? "any") : "any"}
              onSelectionChange={(key) => change({ states: key === "any" || key === null ? [] : [String(key)] })}
            >
              <Option id="any">{t("search-state-any")}</Option>
              <Option id="active">{t("search-state-active")}</Option>
              <Option id="archived">{t("search-state-archived")}</Option>
            </Select>
          )}
          <ComboBox<SearchPlace>
            label={t("search-within")}
            placeholder={t("search-within-anywhere")}
            items={places}
            selectedKey={query.within}
            onSelectionChange={(key) => change({ within: key === null ? null : String(key) })}
          >
            {(p) => <Option id={p.id}>{p.name}</Option>}
          </ComboBox>
          <ComboBox<{ readonly id: string; readonly name: string }>
            label={t("search-author")}
            placeholder={t("search-author-anyone")}
            items={people}
            selectedKey={query.author}
            onSelectionChange={(key) => change({ author: key === null ? null : String(key) })}
          >
            {(p) => <Option id={p.id}>{p.name}</Option>}
          </ComboBox>
          <Select label={t("search-changed")} selectedKey={period} onSelectionChange={(key) => PERIODS.includes(key as Period) && choosePeriod(key as Period)}>
            {PERIODS.map((p) => (
              <Option key={p} id={p}>
                {periodLabel(p, t)}
              </Option>
            ))}
          </Select>
          {period === "custom" && (
            <div className="cl-search-dates">
              <DateTimeField
                label={t("search-changed-from")}
                value={fromDate}
                {...(toDate === null ? {} : { max: toDate })}
                onChange={(at) => {
                  const from = at === null ? null : at.toISOString();
                  setChosenPeriod({ period: "custom", from });
                  change({ modifiedFrom: from });
                }}
              />
              <DateTimeField
                label={t("search-changed-to")}
                value={toDate}
                {...(fromDate === null ? {} : { min: fromDate })}
                onChange={(at) => change({ modifiedTo: at === null ? null : at.toISOString() })}
              />
            </div>
          )}
          <Checkbox isSelected={query.hasAttachment} onChange={(hasAttachment) => change({ hasAttachment })}>
            {t("search-has-attachments")}
          </Checkbox>
          <Checkbox isSelected={query.includeTrashed} onChange={(includeTrashed) => change({ includeTrashed })}>
            {t("search-include-trash")}
          </Checkbox>
        </section>

        <section className="cl-search-lists" aria-labelledby="cl-search-saved-heading">
          <h3 id="cl-search-saved-heading" className="cl-nav-heading">
            {t("search-saved")}
          </h3>
          {saved.length === 0 ? (
            <p className="cl-search-side-none">{t("search-saved-none")}</p>
          ) : (
            <GridList className="cl-search-side-list" aria-labelledby="cl-search-saved-heading" onAction={(key) => choose(String(key))}>
              {saved.map((s) => (
                <GridListItem key={s.id} id={`saved:${s.id}`} textValue={s.name} className="cl-nav-row cl-search-side-row" data-pending={s.pending || undefined}>
                  <Bookmark className="cl-nav-icon" aria-hidden="true" />
                  <span className="cl-nav-name">{s.name}</span>
                  <Button variant="quiet" icon={X} aria-label={t("search-saved-delete", { name: s.name })} onPress={() => onDeleteSaved(s)} />
                </GridListItem>
              ))}
            </GridList>
          )}
        </section>

        {recent.length > 0 && (
          <section className="cl-search-lists" aria-labelledby="cl-search-recent-heading">
            <h3 id="cl-search-recent-heading" className="cl-nav-heading">
              {t("search-recent")}
            </h3>
            <GridList className="cl-search-side-list" aria-labelledby="cl-search-recent-heading" onAction={(key) => choose(String(key))}>
              {recent.map((r, i) => {
                const words = describeQuery(r, t, placeName, (id) => person(id).name);
                return (
                  // Recent searches have no ids; the list is newest first and replaced whole.
                  <GridListItem key={`recent:${String(i)}`} id={`recent:${String(i)}`} textValue={words} className="cl-nav-row cl-search-side-row">
                    <History className="cl-nav-icon" aria-hidden="true" />
                    <span className="cl-nav-name">{words}</span>
                  </GridListItem>
                );
              })}
            </GridList>
          </section>
        )}
      </div>
      <div className="cl-nav-foot">
        <Button variant="secondary" icon={BookmarkPlus} isDisabled={query.text.trim() === "" && !filtered(query)} onPress={() => {
            setOpenings((n) => n + 1);
            setSaving(true);
          }}
        >
          {t("search-save")}
        </Button>
      </div>
      <SaveSearchSheet key={openings} isOpen={saving} onOpenChange={setSaving} suggested={query.text.trim()} onSave={onSave} />
    </nav>
  );
}

/** Asks for the name to save a search under. */
function SaveSearchSheet({
  isOpen,
  onOpenChange,
  suggested,
  onSave,
}: {
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly suggested: string;
  readonly onSave: (name: string) => void;
}): ReactNode {
  const t = useStrings();
  const [name, setName] = useState(() => [...suggested].slice(0, SAVED_SEARCH_NAME_MOST).join(""));
  const trimmed = name.trim();
  const valid = trimmed.length > 0 && [...trimmed].length <= SAVED_SEARCH_NAME_MOST;
  return (
    <Sheet
      title={t("search-save-title")}
      isOpen={isOpen}
      onOpenChange={onOpenChange}
      footer={(close) => (
        <>
          <Button variant="secondary" onPress={close}>
            {t("search-cancel")}
          </Button>
          <Button
            variant="primary"
            isDisabled={!valid}
            onPress={() => {
              if (!valid) return;
              close();
              onSave(trimmed);
            }}
          >
            {t("search-save-confirm")}
          </Button>
        </>
      )}
    >
      {() => (
        <TextField
          label={t("search-save-name")}
          value={name}
          onChange={setName}
          autoFocus
          maxLength={SAVED_SEARCH_NAME_MOST}
          {...(valid || trimmed === "" ? {} : { isInvalid: true, errorMessage: t("search-save-name-long") })}
        />
      )}
    </Sheet>
  );
}
