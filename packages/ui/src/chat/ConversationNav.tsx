/**
 * Chat's navigation (spec 9.6, `focus-chat.png`): a pane in a wide column, the title's panel in
 * a narrow one. "Jump to" finds a conversation, a channel to join, or someone to message;
 * the filters show only the unread, or only what mentions the user. Starred conversations
 * come first, then the joined channels by space, then direct conversations. A badge counts
 * the unread, and stands out when some are about the user.
 */

import { VisuallyHidden } from "react-aria";
import { Hash, Lock, Megaphone, Plus, Star } from "lucide-react";
import { useId, useState, type KeyboardEvent, type ReactNode } from "react";
import {
  ListBox,
  ListBoxItem,
  ToggleButton,
  ToggleButtonGroup,
  type Selection,
} from "react-aria-components";

import { Avatar } from "../avatar/Avatar.tsx";
import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import { useBeside, useStacked } from "../shell/Column.tsx";
import { useChat } from "./environment.tsx";
import { conversationName } from "./names.ts";
import type { ChatConversation, ChatList } from "./types.ts";

import "./conversation-nav.css";

export type NavFilter = "all" | "unread" | "mentions";

export interface ConversationNavProps {
  readonly list: ChatList;
  readonly selected: string | null;
  /** In iOS's stack, whether what is selected is open beside the list. Unless it is, nothing is
      marked: the column beside says nothing is chosen. */
  readonly open?: boolean;
  readonly onSelect: (conversation: string) => void;
  /** Everyone the user may message, by id and name, for "Jump to". */
  readonly people: readonly { readonly id: string; readonly name: string }[];
  /** Opens the direct conversation with one person. */
  readonly onMessagePerson: (person: string) => void;
  /** Starts a new channel in a space, by its "+". */
  readonly onNewChannel: (space: string) => void;
  /** Starts a direct conversation, by the "+" on Direct messages. */
  readonly onNewMessage: () => void;
  /** Who is online, for the dot on their direct conversation. */
  readonly online?: ReadonlySet<string>;
}

function matches(text: string, query: string): boolean {
  return text.toLocaleLowerCase().includes(query.toLocaleLowerCase());
}

export function ConversationNav({
  list,
  selected,
  open = true,
  onSelect,
  people,
  onMessagePerson,
  onNewChannel,
  onNewMessage,
  online,
}: ConversationNavProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  // In iOS's stack the list is a screen of its own, and nothing in it stays chosen; in two
  // columns what is chosen shows beside it, and stays marked in the list (decision 0128).
  const beside = useBeside();
  const marked = !stacked || (beside && open);
  const { person, me } = useChat();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<NavFilter>("all");
  const all = [
    ...list.starred,
    ...list.spaces.flatMap((s) => s.channels),
    ...list.direct,
  ];
  const unread = all.filter((c) => c.unread > 0).length;
  const mentions = all.reduce((sum, c) => sum + c.mentions, 0);
  const keep = (c: ChatConversation) =>
    filter === "unread"
      ? c.unread > 0
      : filter === "mentions"
        ? c.mentions > 0
        : true;
  const name = (c: ChatConversation) => conversationName(c, person, t);
  const navId = useId();

  const row = (c: ChatConversation, place: string): ReactNode => (
    <ListBoxItem
      key={`${place}:${c.id}`}
      id={`${place}:${c.id}`}
      textValue={name(c)}
      className="cl-nav-row"
      data-unread={c.unread > 0 || undefined}
    >
      <RowIcon conversation={c} online={online} />
      {/* Read as one phrase, "platform-dev, 2 unread, 1 about you"; the badge is only seen. */}
      <span className="cl-nav-name" aria-hidden="true">
        {name(c)}
      </span>
      <VisuallyHidden elementType="span">
        {t("chat-nav-row", {
          name: name(c),
          unread: c.unread,
          mentions: c.mentions,
        })}
      </VisuallyHidden>
      {place === "others" && (
        <span className="cl-nav-space">{c.spaceName}</span>
      )}
      {c.unread > 0 && (
        <span
          className="cl-nav-count"
          data-mentions={c.mentions > 0 || undefined}
          aria-hidden="true"
        >
          {c.mentions > 0 ? c.mentions : c.unread}
        </span>
      )}
    </ListBoxItem>
  );

  const searching = query.trim() !== "";
  const found = searching ? all.filter((c) => matches(name(c), query)) : [];
  const joinable = searching
    ? list.others.filter((c) => matches(c.name ?? "", query))
    : [];
  const directWith = new Set(
    list.starred
      .concat(list.direct)
      .filter((c) => c.kind === "direct" && c.participants.length === 1)
      .map((c) => c.participants[0]),
  );
  const someone = searching
    ? people
        .filter(
          (p) => p.id !== me && !directWith.has(p.id) && matches(p.name, query),
        )
        .slice(0, 8)
    : [];

  /** A section of the list: its heading, its rows, and its "+" if it has one. */
  interface Section {
    readonly id: string;
    readonly heading: string;
    readonly rows: readonly ReactNode[];
    readonly add?: { readonly label: string; readonly onPress: () => void };
  }
  const sections: Section[] = [];
  /** A section, if it shows anything or, unfiltered, has something to add. */
  const section = (
    id: string,
    heading: string,
    rows: readonly ChatConversation[],
    place = "list",
    add?: Section["add"],
  ) => {
    const shown = rows.filter(keep);
    if (shown.length > 0 || (add !== undefined && filter === "all")) {
      sections.push({
        id,
        heading,
        rows: shown.map((c) => row(c, place)),
        ...(add === undefined ? {} : { add }),
      });
    }
  };
  if (searching) {
    section("found", t("chat-nav-found"), found);
    section("join", t("chat-nav-join"), joinable, "others");
    if (someone.length > 0) {
      sections.push({
        id: "people",
        heading: t("chat-nav-people"),
        rows: someone.map((p) => (
          <ListBoxItem
            key={`person:${p.id}`}
            id={`person:${p.id}`}
            textValue={p.name}
            className="cl-nav-row"
          >
            <Avatar
              name={p.name}
              color={person(p.id).color}
              size="small"
              decorative
            />
            <span className="cl-nav-name">{p.name}</span>
          </ListBoxItem>
        )),
      });
    }
  } else {
    section("starred", t("chat-nav-starred"), list.starred);
    for (const space of list.spaces) {
      section(space.id, space.name, space.channels, "list", {
        label: t("chat-new-channel-in", { space: space.name }),
        onPress: () => onNewChannel(space.id),
      });
    }
    section("direct", t("chat-nav-direct"), list.direct, "list", {
      label: t("chat-new-message"),
      onPress: onNewMessage,
    });
  }

  const choose = (keys: Selection): void => {
    if (keys === "all") return;
    // A tap on the row already marked takes no mark away. In iOS's two columns it is a choice of
    // it again, which puts the list away where it lies over what is chosen (decision 0131).
    if (keys.size === 0) {
      if (stacked && selected !== null) onSelect(selected);
      return;
    }
    const [key] = keys;
    const [place, id] = String(key).split(":");
    if (id === undefined) return;
    if (place === "person") {
      onMessagePerson(id);
    } else {
      onSelect(id);
    }
    setQuery("");
  };

  const empty = (
    <p className="cl-nav-empty">
      {t(
        searching
          ? "chat-nav-nothing-found"
          : filter === "all"
            ? "chat-nav-no-conversations"
            : "chat-nav-all-read",
      )}
    </p>
  );

  return (
    <nav className="cl-nav" aria-label={t("chat-nav")}>
      <div className="cl-nav-top">
        <SearchField
          label={t("chat-nav-jump")}
          hideLabel
          placeholder={t("chat-nav-jump")}
          value={query}
          onChange={setQuery}
        />
        {!searching && (
          <ToggleButtonGroup
            className="cl-nav-filters"
            aria-label={t("chat-nav-filter")}
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[filter]}
            onSelectionChange={(keys) => {
              const [key] = [...keys];
              if (key === "all" || key === "unread" || key === "mentions")
                setFilter(key);
            }}
          >
            <ToggleButton id="all" className="cl-nav-filter">
              {t("chat-nav-all")}
            </ToggleButton>
            <ToggleButton id="unread" className="cl-nav-filter">
              {t("chat-nav-unread", { count: unread })}
            </ToggleButton>
            <ToggleButton id="mentions" className="cl-nav-filter">
              {t("chat-nav-mentions", { count: mentions })}
            </ToggleButton>
          </ToggleButtonGroup>
        )}
      </div>
      {sections.length > 0 && (
        // One list per section, each named by its heading, so that a section's "+" sits beside
        // its heading without being inside a list, where only options may be. Up and Down still
        // run on from one section to the next.
        <div
          className="cl-nav-list"
          role="group"
          aria-label={t("chat-nav-conversations")}
          onKeyDown={runOn}
        >
          {sections.map((s) => (
            <div key={s.id} className="cl-nav-section">
              <div className="cl-nav-heading cl-chat-nav-heading">
                <span
                  id={`${navId}-${s.id}`}
                  className="cl-chat-nav-heading-text"
                >
                  {s.heading}
                </span>
                {s.add !== undefined && (
                  <Button
                    variant="quiet"
                    icon={Plus}
                    aria-label={s.add.label}
                    onPress={s.add.onPress}
                  />
                )}
              </div>
              {s.rows.length > 0 && (
                <ListBox
                  aria-labelledby={`${navId}-${s.id}`}
                  className="cl-chat-nav-rows"
                  selectionMode="single"
                  selectedKeys={
                    selected === null || !marked ? [] : [`list:${selected}`]
                  }
                  onSelectionChange={choose}
                >
                  {s.rows}
                </ListBox>
              )}
            </div>
          ))}
          {sections.every((s) => s.rows.length === 0) && empty}
        </div>
      )}
      {sections.length === 0 && empty}
    </nav>
  );
}

/** Up from a section's first row, or Down from its last, goes on to the next section's rows. */
function runOn(event: KeyboardEvent<HTMLElement>): void {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  const rows = [
    ...event.currentTarget.querySelectorAll<HTMLElement>('[role="option"]'),
  ];
  const at = rows.findIndex((r) => r === document.activeElement);
  if (at === -1) return;
  const list = rows[at]?.closest('[role="listbox"]');
  const next = rows[at + (event.key === "ArrowDown" ? 1 : -1)];
  if (next !== undefined && next.closest('[role="listbox"]') !== list) {
    event.preventDefault();
    next.focus();
  }
}

function RowIcon({
  conversation: c,
  online,
}: {
  readonly conversation: ChatConversation;
  readonly online: ReadonlySet<string> | undefined;
}): ReactNode {
  const { person } = useChat();
  if (c.kind === "direct") {
    const first = c.participants[0];
    const p = first === undefined ? null : person(first);
    return (
      <span className="cl-nav-avatar">
        {p !== null && (
          <Avatar name={p.name} color={p.color} size="small" decorative />
        )}
        {c.participants.length === 1 &&
          first !== undefined &&
          online?.has(first) && (
            <span className="cl-nav-online" aria-hidden="true" />
          )}
      </span>
    );
  }
  const Icon = c.starred
    ? Star
    : c.kind === "private"
      ? Lock
      : c.kind === "announcement"
        ? Megaphone
        : Hash;
  return <Icon className="cl-nav-icon" aria-hidden="true" focusable="false" />;
}
