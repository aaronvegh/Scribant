/**
 * Mail's mailboxes (spec 8.3, `focus-mail.png`): a pane in a wide column, the title's panel in a
 * narrow one. Write is at the top. The user's own mailbox comes first, with its Inbox, Starred,
 * Sent, Drafts, Archive and Trash, then their folders and labels; then the role mailboxes of
 * their groups, as shared inboxes, and the mailboxes they are a delegate for. A count says how
 * much in an Inbox is unread, and how many drafts there are.
 *
 * Conversations dragged from one of the user's own lists can be dropped on its Inbox, Archive,
 * Trash, a folder, to move them there, or a label, to label them (decision 0080). The list
 * under the pointer is marked while it would take them.
 */

import { Archive, File, Folder, Inbox, PenLine, Send, Settings, ShieldAlert, Star, Tag, Trash2, Users } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { Header, ListBox, ListBoxItem, ListBoxSection } from "react-aria-components";
import { VisuallyHidden } from "react-aria";

import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useChat } from "../chat/environment.tsx";
import { useStacked } from "../shell/Column.tsx";
import { useDropArea } from "./drag.tsx";
import { droppable, folderKey } from "./places.ts";
import type { Mailbox, MailFolder, MailNavigationData, MailPlace } from "./types.ts";

import "../chat/conversation-nav.css";
import "./mail-nav.css";

export interface MailNavProps {
  readonly navigation: MailNavigationData;
  /** What the list shows now. */
  readonly place: MailPlace | null;
  readonly onSelect: (place: MailPlace) => void;
  readonly onWrite: () => void;
  readonly onSettings: () => void;
  /** Conversations dropped on one of the user's own lists, by id; without it, nothing drops. */
  readonly onDrop?: (conversations: readonly string[], place: MailPlace) => void;
  /** The user's mail held in quarantine (spec 6.8): a row after Trash, chosen or not. */
  readonly quarantine?: { readonly count: number; readonly chosen: boolean; readonly onSelect: () => void };
}

/** A mailbox's name: "support@", or its person's name. */
export function mailboxName(mailbox: Mailbox, person: (id: string) => { readonly name: string }): string {
  if (mailbox.address !== null) return `${mailbox.address}@`;
  return mailbox.user === null ? (mailbox.name ?? "") : person(mailbox.user).name;
}

interface Row {
  readonly key: string;
  readonly place: MailPlace;
  readonly icon: LucideIcon;
  readonly name: string;
  readonly count: number;
}

/** The navigation row an element is in: its key. */
function rowKeyOf(target: Element): string | null {
  return target.closest("[data-key]")?.getAttribute("data-key") ?? null;
}

export function MailNav({ navigation, place, onSelect, onWrite, onSettings, onDrop, quarantine }: MailNavProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  const { person } = useChat();
  const own = navigation.mailboxes.find((m) => m.own) ?? null;
  const shared = navigation.mailboxes.filter((m) => !m.own && m.kind === "role");
  const delegated = navigation.mailboxes.filter((m) => !m.own && m.kind !== "role");

  const rows = new Map<string, Row>();
  const add = (row: Row): Row => {
    rows.set(row.key, row);
    return row;
  };
  const list = (folder: MailFolder, icon: LucideIcon, name: string, count = 0): Row | null =>
    own === null ? null : add({ key: `own:${folderKey(folder)}`, place: { kind: "mailbox", mailbox: own.id, folder }, icon, name, count });
  const mailboxRow = (mailbox: Mailbox): Row =>
    add({
      key: `box:${mailbox.id}`,
      place: { kind: "mailbox", mailbox: mailbox.id, folder: { kind: "inbox" } },
      icon: mailbox.kind === "role" ? Inbox : Users,
      name: mailboxName(mailbox, person),
      count: mailbox.unread,
    });

  const mine = [
    list({ kind: "inbox" }, Inbox, t("mail-inbox"), own?.unread ?? 0),
    list({ kind: "starred" }, Star, t("mail-starred")),
    list({ kind: "sent" }, Send, t("mail-sent")),
    add({ key: "drafts", place: { kind: "drafts" }, icon: File, name: t("mail-drafts"), count: navigation.drafts }),
    list({ kind: "archive" }, Archive, t("mail-archive")),
    list({ kind: "trash" }, Trash2, t("mail-trash")),
    quarantine === undefined || own === null
      ? null
      : add({ key: "quarantine", place: { kind: "mailbox", mailbox: own.id, folder: { kind: "inbox" } }, icon: ShieldAlert, name: t("mail-quarantine"), count: quarantine.count }),
  ].filter((r): r is Row => r !== null);
  const folders = navigation.folders.map((f) => list({ kind: "folder", id: f.id }, Folder, f.name)).filter((r): r is Row => r !== null);
  const labels = navigation.labels.map((l) => list({ kind: "label", id: l.id }, Tag, l.name)).filter((r): r is Row => r !== null);
  const sharedRows = shared.map(mailboxRow);
  const delegatedRows = delegated.map(mailboxRow);

  // The row for what the list shows: a shared mailbox's row stands for all its lists.
  const selected = (() => {
    if (quarantine?.chosen === true) return "quarantine";
    if (place === null) return null;
    if (place.kind === "drafts") return "drafts";
    if (own !== null && place.mailbox === own.id) return `own:${folderKey(place.folder)}`;
    return `box:${place.mailbox}`;
  })();

  const accepts = (key: string): boolean => {
    // Nothing is dropped into quarantine: only the gateway puts mail there.
    if (key === "quarantine") return false;
    const found = rows.get(key);
    return found !== undefined && droppable(found.place, own?.id ?? null);
  };
  // The row a drag of conversations is over, while it would take them.
  const area = useRef<HTMLDivElement>(null);
  const [dropOn, setDropOn] = useState<string | null>(null);
  useDropArea(
    area,
    (target) => {
      const key = rowKeyOf(target);
      return onDrop !== undefined && key !== null && accepts(key);
    },
    (target) => setDropOn(target === null ? null : rowKeyOf(target)),
    (target, conversations) => {
      const found = rows.get(rowKeyOf(target) ?? "");
      if (found !== undefined && onDrop !== undefined && conversations.length > 0) onDrop(conversations, found.place);
    },
  );

  const row = (r: Row): ReactNode => (
    <ListBoxItem key={r.key} id={r.key} textValue={r.name} className="cl-nav-row" data-unread={r.count > 0 || undefined} data-drop-on={dropOn === r.key || undefined}>
      <r.icon className="cl-nav-icon" aria-hidden="true" focusable="false" />
      <span className="cl-nav-name" aria-hidden="true">
        {r.name}
      </span>
      <VisuallyHidden elementType="span">{r.count > 0 ? t("mail-nav-row", { name: r.name, count: r.count }) : r.name}</VisuallyHidden>
      {r.count > 0 && (
        <span className="cl-nav-count" data-mentions={r.key === "own:inbox" || undefined} aria-hidden="true">
          {r.count}
        </span>
      )}
    </ListBoxItem>
  );
  const section = (id: string, heading: string | null, shown: readonly Row[]): ReactNode =>
    shown.length === 0 ? null : (
      <ListBoxSection key={id} id={id} className="cl-nav-section">
        {heading === null ? <Header className="cl-mail-nav-unheaded">{t("mail-nav-mine")}</Header> : <Header className="cl-nav-heading">{heading}</Header>}
        {shown.map(row)}
      </ListBoxSection>
    );

  return (
    <nav className="cl-nav cl-mail-nav-pane" aria-label={t("mail-nav")}>
      {/* In iOS's stack the system's bar names the screen (decision 0127), and its compose item
          writes a mail (decision 0129). */}
      {!stacked && (
        <div className="cl-mail-nav-top">
          <span className="cl-mail-nav-title">{t("mail-nav-title")}</span>
          <Button variant="primary" icon={PenLine} onPress={onWrite}>
            {t("mail-write")}
          </Button>
        </div>
      )}
      {own === null ? (
        <p className="cl-nav-empty">{t("mail-nav-opening")}</p>
      ) : (
        <div ref={area} className="cl-mail-nav-lists">
        <ListBox
          className="cl-nav-list"
          aria-label={t("mail-nav-mailboxes")}
          selectionMode="single"
          disallowEmptySelection
          // In iOS's stack the place chosen is the screen over this one, and no row stays chosen: a tap
          // on any, the last one too, opens it (decision 0127).
          selectedKeys={selected === null || stacked ? [] : [selected]}
          onSelectionChange={(keys) => {
            if (keys === "all") return;
            const [key] = keys;
            if (key === "quarantine") {
              quarantine?.onSelect();
              return;
            }
            const found = rows.get(String(key));
            if (found !== undefined) onSelect(found.place);
          }}
        >
          {section("mine", null, mine)}
          {section("folders", t("mail-nav-folders"), folders)}
          {section("labels", t("mail-nav-labels"), labels)}
          {section("shared", t("mail-nav-shared"), sharedRows)}
          {section("delegated", t("mail-nav-delegated"), delegatedRows)}
        </ListBox>
        </div>
      )}
      <div className="cl-nav-foot">
        <Button variant="secondary" icon={Settings} onPress={onSettings}>
          {t("mail-settings")}
        </Button>
      </div>
    </nav>
  );
}
