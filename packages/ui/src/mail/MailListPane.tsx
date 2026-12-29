/**
 * A mailbox's list (spec 8.3, `focus-mail.png`): its conversations, newest first, each shown by
 * its newest item, as the core gives it: outside Sent, the conversation's newest (decision 0079). The search box narrows the list to what it holds; the filters show all,
 * only the unread, or only what needs a reply: a response asked for by a time and not yet given
 * ("Waiting on me"), or a decision. In Sent, the last filter is instead what others have yet to
 * answer ("Waiting on others").
 *
 * A row shows the sender, or for Sent who it went to, the subject, the start of the text and the
 * time. Unread rows are marked; a row says when it is starred, important, awaited, claimed, or
 * was not sent. A mailbox not the user's own has a chooser for its other lists. Older mail is
 * read back at the foot, until the device holds all of it.
 *
 * Rows are chosen as in a Mac list (decision 0080): a click chooses one, ⌘-click adds or takes
 * one away, ⇧-click and ⇧-arrow choose a run, ⌘A all. A right-click offers what can be done to
 * what is chosen, Delete moves it to the Trash, and chosen rows can be dragged onto the
 * mailbox's lists, by pointer (./drag.tsx). After Archive, Move or Delete, the next row is chosen.
 * The Trash can be emptied; deleting from it asks first. A double-click or Return opens a
 * conversation in a window of its own, where there is one to open. A click on the empty part
 * of the list, below its rows, chooses nothing.
 *
 * Under touch a row is swiped, as in Apple's Mail (./swipe.tsx, decision 0146): from the leading
 * edge to mark it read or unread, and from the trailing edge to archive, delete or star it. In
 * the Archive and the Trash, Move to Inbox stands in Archive's place; deleting from the Trash
 * still asks first.
 */

import { AlertCircle, Archive, CircleDot, Clock, Inbox, Mail, MailOpen, Paperclip, Pencil, Star, StarOff, Trash2 } from "lucide-react";
import { Fragment, useRef, useState, type ReactNode } from "react";
import { GridList, GridListItem, ToggleButton, ToggleButtonGroup, type Selection } from "react-aria-components";
import { mergeProps, VisuallyHidden } from "react-aria";

import { Avatar } from "../avatar/Avatar.tsx";
import { Badge } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { Dialog } from "../dialog/Dialog.tsx";
import { ContextMenu, MenuItem, MenuSeparator, type Point } from "../menu/Menu.tsx";
import { usePressMenu } from "../menu/PressMenu.tsx";
import { useChat } from "../chat/environment.tsx";
import { useIdiom } from "../idiom/useIdiom.ts";
import { useStacked } from "../shell/Column.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import { Select } from "../select/Select.tsx";
import { ConfirmDelete } from "./ConfirmDelete.tsx";
import { MailListMenu, type MailListActions } from "./MailListMenu.tsx";
import { useRowDrag } from "./drag.tsx";
import { useRowSwipe, type RowSwipes, type SwipeAction } from "./swipe.tsx";
import { folderKey, folderOf } from "./places.ts";
import type { MailDraft, MailFolder, MailRow, MailTag } from "./types.ts";
import { useMailWords } from "./words.ts";

import "./mail-list.css";

export type ListFilter = "all" | "unread" | "reply" | "waiting";

export interface MailListPaneProps {
  /** What the list is: "Inbox", "support@". */
  readonly title: string;
  /** Its rows; null while loading. */
  readonly rows: readonly MailRow[] | null;
  /** For the Sent list: rows name who it went to. */
  readonly sent?: boolean;
  /** The conversations chosen, by id; one is open beside the list. */
  readonly selected: readonly string[];
  readonly onSelect: (rows: readonly MailRow[]) => void;
  /** Opens a conversation in a window of its own: a double-click or Return. Without it, either chooses it. */
  readonly onOpen?: (row: MailRow) => void;
  /** Which list it is, for what its menu offers. */
  readonly list?: MailFolder;
  /** What can be done to rows; without it, there is no menu, Delete or dragging. */
  readonly actions?: MailListActions;
  readonly folders?: readonly MailTag[];
  readonly labels?: readonly MailTag[];
  /** Whether rows can be dragged onto the mailbox's lists: the user's own mailbox's. */
  readonly draggable?: boolean;
  /** For a mailbox not the user's own: its list, and the lists to choose from. */
  readonly folder?: MailFolder;
  readonly onFolder?: (folder: MailFolder) => void;
  /** Whether older mail may be read back, and reads it. */
  readonly more?: boolean;
  readonly onMore?: () => void;
  readonly loadingMore?: boolean;
  /** Why Mail refused a row's item, in words. */
  readonly refusal?: (row: MailRow) => string;
  /** Under the filters: which of a support mailbox's tickets it shows. */
  readonly picker?: ReactNode;
  /** A row's own marks, in place of its claim: a ticket's status and priority. */
  readonly marks?: (row: MailRow) => ReactNode;
  /** Whether the Unread and Needs reply filters are offered: not for quarantine. */
  readonly filters?: boolean;
}

/** Whether a row needs a reply: a response asked for by a time and not given, or a decision. */
function needsReply(row: MailRow): boolean {
  return row.waitingOnMe !== null || row.awaitingDecision;
}

export function MailListPane({
  title,
  rows,
  sent = false,
  selected,
  onSelect,
  onOpen,
  list = { kind: "inbox" },
  actions,
  folders = [],
  labels = [],
  draggable = false,
  folder,
  onFolder,
  more = false,
  onMore,
  loadingMore = false,
  refusal,
  picker,
  marks,
  filters = true,
}: MailListPaneProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<ListFilter>("all");
  const all = rows ?? [];
  const unread = all.filter((r) => r.unread).length;
  const reply = all.filter(needsReply).length;
  const waiting = all.filter((r) => r.waitingOnOthers !== null).length;
  const q = query.trim().toLocaleLowerCase();
  const sender = (r: MailRow) => (sent ? t("mail-to", { who: words.list(r.to.map((p) => person(p).name)) }) : person(r.from).name);
  const shown = all.filter(
    (r) =>
      (filter === "unread" ? r.unread : filter === "reply" ? needsReply(r) : filter === "waiting" ? r.waitingOnOthers !== null : true) &&
      (q === "" || [r.subject, r.snippet, sender(r)].some((text) => text.toLocaleLowerCase().includes(q))),
  );
  const trash = list.kind === "trash";
  const chosen = shown.filter((r) => selected.includes(r.conversation));
  const rowsOf = (keys: Iterable<unknown>): MailRow[] => {
    const wanted = new Set([...keys].map(String));
    return shown.filter((r) => wanted.has(r.conversation));
  };

  // The right-click menu, at the pointer, for the rows it acts on.
  const [menu, setMenu] = useState<{ readonly at: Point; readonly rows: readonly MailRow[] } | null>(null);
  // Under iOS's shell a long press on a row opens the system's menu, with the same items as the
  // right-click's (decision 0133). It acts on what is chosen if the row is among it, and else on
  // the row alone, which it leaves unchosen: choosing a row opens it, and a press does not.
  const [pressed, setPressed] = useState<readonly MailRow[] | null>(null);
  const rowOf = (element: Element): MailRow | undefined => shown.find((r) => r.conversation === element.getAttribute("data-key"));
  const press = usePressMenu({
    enabled: actions !== undefined,
    find: (target) => {
      const row = target.closest("[data-key]");
      return row !== null && rowOf(row) !== undefined ? row : null;
    },
    onArm: (element) => {
      const row = rowOf(element);
      if (row !== undefined) setPressed(selected.includes(row.conversation) ? chosen : [row]);
    },
  });
  // Rows to delete for good, once the person agrees; or the whole Trash.
  const [deleting, setDeleting] = useState<{ readonly rows: readonly MailRow[]; readonly emptying: boolean } | null>(null);

  /**
   * Chooses the row after those going away, or before them at the end, as Mac mail does, when
   * what goes away is chosen. A row acted on unchosen, from a long press or a swipe, leaves what
   * is chosen as it was: in iOS's stack, choosing a row opens it.
   */
  const chooseNext = (going: readonly MailRow[]): void => {
    if (!going.some((r) => selected.includes(r.conversation))) return;
    const gone = new Set(going.map((r) => r.conversation));
    const last = Math.max(...going.map((r) => shown.indexOf(r)));
    const next = shown.slice(last + 1).find((r) => !gone.has(r.conversation)) ?? [...shown.slice(0, last)].reverse().find((r) => !gone.has(r.conversation));
    onSelect(next === undefined ? [] : [next]);
  };
  const remove = (going: readonly MailRow[]): void => {
    if (actions === undefined || going.length === 0) return;
    if (trash) {
      setDeleting({ rows: going, emptying: false });
      return;
    }
    chooseNext(going);
    actions.onDelete(going);
  };

  // A row's swipes under touch, from each side's edge inward.
  const idiom = useIdiom();
  const swipesOf = (row: MailRow): RowSwipes => {
    if (actions === undefined) return { leading: [], trailing: [] };
    const read: SwipeAction = {
      id: "read",
      label: t(row.unread ? "mail-swipe-read" : "mail-swipe-unread"),
      icon: row.unread ? MailOpen : Mail,
      tone: "read",
      removes: false,
      run: () => actions.onRead([row], row.unread),
    };
    const file = (folder: "inbox" | "archive"): SwipeAction => ({
      id: folder,
      label: t(folder === "inbox" ? "mail-inbox" : "mail-archive-action"),
      icon: folder === "inbox" ? Inbox : Archive,
      tone: folder,
      removes: true,
      run: () => {
        chooseNext([row]);
        actions.onMove([row], folder);
      },
    });
    const del: SwipeAction = {
      id: "delete",
      label: t("mail-delete"),
      icon: Trash2,
      tone: "delete",
      // From the Trash it asks first: the row comes back, and goes once the person agrees.
      removes: !trash,
      run: () => remove([row]),
    };
    const star: SwipeAction = {
      id: "star",
      label: t(row.starred ? "mail-unstar" : "mail-star"),
      icon: row.starred ? StarOff : Star,
      tone: "star",
      removes: false,
      run: () => actions.onStar([row], !row.starred),
    };
    const out = list.kind === "archive" || trash ? file("inbox") : file("archive");
    return { leading: [read], trailing: trash ? [out, del] : [out, del, star] };
  };
  const swipe = useRowSwipe({
    enabled: idiom === "touch" && actions !== undefined,
    actionsFor: (key) => {
      const row = shown.find((r) => r.conversation === key);
      return row === undefined ? null : swipesOf(row);
    },
  });

  const drag = useRowDrag({
    enabled: draggable && actions !== undefined,
    selected,
    onSelect: (conversations) => onSelect(rowsOf(conversations)),
    label: (conversations) => {
      const [first] = conversations;
      const row = conversations.length === 1 ? shown.find((r) => r.conversation === first) : undefined;
      return row === undefined ? t("mail-dragging", { count: conversations.length }) : row.subject === "" ? t("mail-no-subject") : row.subject;
    },
  });

  // The list's own record of what is chosen, with where a run started: what ⇧-click extends
  // from. Given back while it still holds what is chosen, since a plain list of keys has no
  // start, and ⇧-click would choose the clicked row alone.
  const lastSelection = useRef<Selection | null>(null);
  const kept = lastSelection.current;
  const selectedKeys =
    kept !== null && kept !== "all" && kept.size === selected.length && selected.every((k) => kept.has(k)) ? kept : selected;

  return (
    <section className="cl-mail-list-pane" aria-label={title}>
      <div className="cl-mail-list-top">
        <SearchField label={t("mail-search")} hideLabel placeholder={t("mail-search")} value={query} onChange={setQuery} />
        <div className="cl-mail-list-controls">
          {filters && (
            <ToggleButtonGroup
              className="cl-nav-filters"
              aria-label={t("mail-filter")}
              selectionMode="single"
              disallowEmptySelection
              selectedKeys={[filter]}
              onSelectionChange={(keys) => {
                const [key] = [...keys];
                if (key === "all" || key === "unread" || key === "reply" || key === "waiting") setFilter(key);
              }}
            >
              <ToggleButton id="all" className="cl-nav-filter">
                {t("mail-filter-all")}
              </ToggleButton>
              <ToggleButton id="unread" className="cl-nav-filter">
                {t("mail-filter-unread", { count: unread })}
              </ToggleButton>
              {sent ? (
                <ToggleButton id="waiting" className="cl-nav-filter">
                  {t("mail-filter-waiting", { count: waiting })}
                </ToggleButton>
              ) : (
                <ToggleButton id="reply" className="cl-nav-filter">
                  {t("mail-filter-reply", { count: reply })}
                </ToggleButton>
              )}
            </ToggleButtonGroup>
          )}
          {folder !== undefined && onFolder !== undefined && (
            <div className="cl-mail-list-folder">
              <Select
                label={t("mail-list-choose")}
                hideLabel
                selectedKey={folderKey(folder)}
                onSelectionChange={(key) => {
                  const chosen = key === null ? null : folderOf(String(key));
                  if (chosen !== null) onFolder(chosen);
                }}
              >
                <Option id="inbox">{t("mail-inbox")}</Option>
                <Option id="starred">{t("mail-starred")}</Option>
                <Option id="sent">{t("mail-sent")}</Option>
                <Option id="archive">{t("mail-archive")}</Option>
              </Select>
            </div>
          )}
        </div>
        {picker !== undefined && <div className="cl-mail-list-tickets">{picker}</div>}
      </div>
      {rows === null ? (
        <p className="cl-mail-list-empty">{t("mail-loading")}</p>
      ) : (
        <div
          className="cl-mail-rows-frame"
          {...mergeProps(press.pressProps, { onPointerDownCapture: drag.onPointerDownCapture }, swipe.frameProps)}
          onClick={(event) => {
            if (onBlank(event) && selected.length > 0) onSelect([]);
          }}
          onContextMenu={(event) => {
            if (actions === undefined) return;
            const key = event.target instanceof Element ? event.target.closest("[data-key]")?.getAttribute("data-key") : null;
            const row = shown.find((r) => r.conversation === key);
            if (row === undefined) return;
            event.preventDefault();
            // A right-click on a row not chosen acts on it alone, and chooses it.
            const acted = selected.includes(row.conversation) ? chosen : [row];
            if (!selected.includes(row.conversation)) onSelect([row]);
            setMenu({ at: { x: event.clientX, y: event.clientY }, rows: acted });
          }}
          onKeyDown={(event) => {
            if ((event.key === "Backspace" || event.key === "Delete") && !event.altKey && !event.ctrlKey && chosen.length > 0) {
              event.preventDefault();
              remove(chosen);
            }
          }}
        >
        <GridList
          className="cl-mail-rows"
          aria-label={t("mail-list-label", { list: title })}
          selectionMode="multiple"
          selectionBehavior="replace"
          selectedKeys={selectedKeys}
          onAction={(key) => {
            const row = shown.find((r) => r.conversation === key);
            if (row === undefined) return;
            // A tap is the action on a touch screen. In iOS's stack it opens the conversation as
            // a screen over the list, and never a window of its own (decision 0127).
            if (onOpen === undefined || stacked) onSelect([row]);
            else onOpen(row);
          }}
          onSelectionChange={(keys: Selection) => {
            lastSelection.current = keys;
            onSelect(keys === "all" ? shown : rowsOf(keys));
          }}
          renderEmptyState={() => <p className="cl-mail-list-empty">{t(q !== "" ? "mail-nothing-found" : filter === "all" ? "mail-list-empty" : "mail-list-all-done")}</p>}
        >
          {shown.map((r) => (
            <GridListItem
              key={r.conversation}
              id={r.conversation}
              textValue={`${sender(r)}, ${r.subject}`}
              className="cl-mail-row"
              data-unread={r.unread || undefined}
              data-pending={r.pending || undefined}
            >
              <RowBody row={r} sender={sender(r)} at={words.short(new Date(r.at))} date={words.date} {...(refusal === undefined ? {} : { refusal: refusal(r) })} {...(marks === undefined ? {} : { marks: marks(r) })} />
              {swipe.behind(r.conversation)}
            </GridListItem>
          ))}
        </GridList>
        {drag.preview}
        </div>
      )}
      {actions !== undefined && (
        <ContextMenu at={menu?.at ?? null} onClose={() => setMenu(null)} aria-label={t("mail-row-actions", { count: menu?.rows.length ?? 0 })}>
          {menu !== null && (
            <MailListMenu
              rows={menu.rows}
              list={list}
              folders={folders}
              labels={labels}
              actions={actions}
              onDelete={() => remove(menu.rows)}
              onRemoving={() => chooseNext(menu.rows)}
            />
          )}
        </ContextMenu>
      )}
      {actions !== undefined &&
        pressed !== null &&
        press.read(
          <MailListMenu
            rows={pressed}
            list={list}
            folders={folders}
            labels={labels}
            actions={actions}
            onDelete={() => remove(pressed)}
            onRemoving={() => chooseNext(pressed)}
          />,
        )}
      {actions !== undefined && (
        <ConfirmDelete
          count={deleting === null ? null : deleting.rows.length}
          emptying={deleting?.emptying ?? false}
          onCancel={() => setDeleting(null)}
          onDelete={() => {
            if (deleting === null) return;
            if (!deleting.emptying) chooseNext(deleting.rows);
            actions.onDelete(deleting.rows);
          }}
        />
      )}
      {trash && actions !== undefined && all.length > 0 && (
        <div className="cl-mail-list-more">
          <Button variant="quiet" icon={Trash2} onPress={() => setDeleting({ rows: all, emptying: true })}>
            {t("mail-empty-trash")}
          </Button>
        </div>
      )}
      {rows !== null && more && onMore !== undefined && (
        <div className="cl-mail-list-more">
          <Button variant="quiet" onPress={onMore} isDisabled={loadingMore}>
            {t(loadingMore ? "mail-loading-older" : "mail-load-older")}
          </Button>
        </div>
      )}
    </section>
  );
}

function RowBody({
  row: r,
  sender,
  at,
  date,
  refusal,
  marks,
}: {
  readonly row: MailRow;
  readonly sender: string;
  readonly at: string;
  readonly date: (at: Date) => string;
  readonly refusal?: string;
  readonly marks?: ReactNode;
}): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const who = person(r.from);
  // Marked when anyone outside is in it: a sender, or whom its newest item went to.
  const outside = who.outside === true || r.outside === true || r.to.some((id) => person(id).outside === true);
  return (
    <>
      <span className="cl-mail-row-dot" aria-hidden="true">
        {r.unread && <CircleDot className="cl-mail-row-dot-icon" />}
      </span>
      <Avatar name={who.name} color={who.color} decorative />
      <span className="cl-mail-row-main">
        <span className="cl-mail-row-line">
          <span className="cl-mail-row-sender">{sender}</span>
          {outside && <Badge tone="outside">{t("mail-outside")}</Badge>}
          {r.count > 1 && <span className="cl-mail-row-count">{r.count}</span>}
          {r.attached && <Paperclip className="cl-mail-row-attached" aria-label={t("mail-attached")} />}
          {r.starred && <Star className="cl-mail-row-star" aria-label={t("mail-starred")} />}
          <time className="cl-mail-row-time" dateTime={r.at}>
            {at}
          </time>
        </span>
        <span className="cl-mail-row-subject">{r.subject === "" ? t("mail-no-subject") : r.subject}</span>
        {r.snippet !== "" && <span className="cl-mail-row-snippet">{r.snippet}</span>}
        <RowMarks row={r} date={date} {...(refusal === undefined ? {} : { refusal })} {...(marks === undefined ? {} : { own: marks })} />
      </span>
      {r.unread && <VisuallyHidden elementType="span">{t("mail-unread")}</VisuallyHidden>}
    </>
  );
}

function RowMarks({ row: r, date, refusal, own }: { readonly row: MailRow; readonly date: (at: Date) => string; readonly refusal?: string; readonly own?: ReactNode }): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const marks: ReactNode[] = [];
  if (r.refused !== null) {
    marks.push(
      <Badge key="refused" tone="danger" icon={AlertCircle}>
        {refusal === undefined ? t("mail-not-sent") : t("mail-not-sent-because", { reason: refusal })}
      </Badge>,
    );
  }
  if (r.undelivered === true) {
    marks.push(
      <Badge key="undelivered" tone="danger" icon={AlertCircle}>
        {t("mail-mark-undelivered")}
      </Badge>,
    );
  }
  if (r.importance === "high") {
    marks.push(
      <Badge key="important" tone="accent">
        {t("mail-important")}
      </Badge>,
    );
  }
  if (r.awaitingDecision) {
    marks.push(
      <Badge key="decide" tone="info">
        {t("mail-awaiting-decision")}
      </Badge>,
    );
  }
  if (r.waitingOnMe !== null) {
    marks.push(
      <Badge key="respond" tone="neutral" icon={Clock}>
        {t("mail-respond-by", { date: date(new Date(r.waitingOnMe)) })}
      </Badge>,
    );
  }
  if (r.waitingOnOthers !== null) {
    marks.push(
      <Badge key="waiting" tone="neutral" icon={Clock}>
        {t("mail-waiting-by", { date: date(new Date(r.waitingOnOthers)) })}
      </Badge>,
    );
  }
  if (own !== undefined) marks.push(<Fragment key="own">{own}</Fragment>);
  else if (r.claim !== null) {
    marks.push(
      <Badge key="claim" tone={r.claim.done ? "success" : "neutral"}>
        {t(r.claim.done ? "mail-claim-done" : "mail-claimed-by", { who: person(r.claim.by).name })}
      </Badge>,
    );
  }
  return marks.length === 0 ? null : <span className="cl-mail-row-marks">{marks}</span>;
}

/** Whether a click landed on the empty part of a list: on none of its rows. */
function onBlank(event: { readonly target: EventTarget; readonly button: number }): boolean {
  return event.button === 0 && event.target instanceof Element && event.target.closest("[data-key]") === null;
}

export interface DraftListPaneProps {
  readonly drafts: readonly MailDraft[] | null;
  /** The drafts chosen, by id; with one, it is shown in the reading pane. */
  readonly selected?: readonly string[];
  /** Chooses drafts, or none. */
  readonly onSelect?: (drafts: readonly MailDraft[]) => void;
  /** Opens a draft in its compose window: a double-click or Return. */
  readonly onOpen: (draft: MailDraft) => void;
  /** Deletes drafts for good, once the person has agreed; without it, there is no menu or Delete. */
  readonly onDelete?: (drafts: readonly MailDraft[]) => void;
}

const NO_DRAFTS: readonly string[] = [];

/**
 * The user's drafts, the newest saved first; a scheduled one says when it sends. A click shows
 * one in the reading pane; a double-click or Return opens it to write.
 *
 * Drafts are chosen as a mailbox's rows are (decision 0080): ⌘-click adds or takes one away,
 * ⇧-click and ⇧-arrow choose a run, ⌘A all, and a click below the rows none. A right-click
 * offers Edit and Delete, and the Delete key deletes what is chosen. A draft is in no Trash, so
 * deleting one asks first; the next draft is then chosen.
 */
export function DraftListPane({ drafts, selected = NO_DRAFTS, onSelect, onOpen, onDelete }: DraftListPaneProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const all = drafts ?? [];
  const chosen = all.filter((d) => selected.includes(d.id));
  const [menu, setMenu] = useState<{ readonly at: Point; readonly drafts: readonly MailDraft[] } | null>(null);
  // Under iOS's shell, a long press's system menu, as in the mailbox's list (decision 0133).
  const [pressed, setPressed] = useState<readonly MailDraft[] | null>(null);
  const draftOf = (element: Element): MailDraft | undefined => all.find((d) => d.id === element.getAttribute("data-key"));
  const press = usePressMenu({
    enabled: onDelete !== undefined,
    find: (target) => {
      const row = target.closest("[data-key]");
      return row !== null && draftOf(row) !== undefined ? row : null;
    },
    onArm: (element) => {
      const draft = draftOf(element);
      if (draft !== undefined) setPressed(selected.includes(draft.id) ? chosen : [draft]);
    },
  });
  const [deleting, setDeleting] = useState<readonly MailDraft[] | null>(null);
  // As in the mailbox's list: the list's own record of what is chosen, for ⇧-click's start.
  const lastSelection = useRef<Selection | null>(null);
  const kept = lastSelection.current;
  const selectedKeys = kept !== null && kept !== "all" && kept.size === selected.length && selected.every((k) => kept.has(k)) ? kept : selected;

  const remove = (going: readonly MailDraft[]): void => {
    if (onDelete === undefined || going.length === 0) return;
    setDeleting(going);
  };
  /** Chooses the draft after those going away, or before them at the end. */
  const chooseNext = (going: readonly MailDraft[]): void => {
    const gone = new Set(going.map((d) => d.id));
    const last = Math.max(...going.map((d) => all.indexOf(d)));
    const next = all.slice(last + 1).find((d) => !gone.has(d.id)) ?? [...all.slice(0, last)].reverse().find((d) => !gone.has(d.id));
    onSelect?.(next === undefined ? [] : [next]);
  };
  const count = deleting?.length ?? 0;
  const draftItems = (acted: readonly MailDraft[]): ReactNode => (
    <>
      {acted.length === 1 && (
        <>
          <MenuItem
            id="edit"
            icon={Pencil}
            onAction={() => {
              const [only] = acted;
              if (only !== undefined) onOpen(only);
            }}
          >
            {t("mail-draft-edit")}
          </MenuItem>
          <MenuSeparator />
        </>
      )}
      <MenuItem id="delete" icon={Trash2} variant="danger" shortcut="Backspace" onAction={() => remove(acted)}>
        {t("mail-delete")}
      </MenuItem>
    </>
  );

  return (
    <section className="cl-mail-list-pane" aria-label={t("mail-drafts")}>
      {drafts === null ? (
        <p className="cl-mail-list-empty">{t("mail-loading")}</p>
      ) : (
        <div
          className="cl-mail-rows-frame"
          {...press.pressProps}
          onClick={(event) => {
            if (onBlank(event) && selected.length > 0) onSelect?.([]);
          }}
          onContextMenu={(event) => {
            if (onDelete === undefined) return;
            const key = event.target instanceof Element ? event.target.closest("[data-key]")?.getAttribute("data-key") : null;
            const draft = all.find((d) => d.id === key);
            if (draft === undefined) return;
            event.preventDefault();
            // A right-click on a draft not chosen acts on it alone, and chooses it.
            const acted = selected.includes(draft.id) ? chosen : [draft];
            if (!selected.includes(draft.id)) onSelect?.([draft]);
            setMenu({ at: { x: event.clientX, y: event.clientY }, drafts: acted });
          }}
          onKeyDown={(event) => {
            if ((event.key === "Backspace" || event.key === "Delete") && !event.altKey && !event.ctrlKey && chosen.length > 0) {
              event.preventDefault();
              remove(chosen);
            }
          }}
        >
          <GridList
            className="cl-mail-rows"
            aria-label={t("mail-drafts")}
            {...(onSelect === undefined
              ? {}
              : {
                  selectionMode: "multiple" as const,
                  selectionBehavior: "replace" as const,
                  selectedKeys,
                  onSelectionChange: (keys: Selection) => {
                    lastSelection.current = keys;
                    onSelect(keys === "all" ? all : all.filter((d) => keys.has(d.id)));
                  },
                })}
            onAction={(key) => {
              const draft = all.find((d) => d.id === key);
              if (draft !== undefined) onOpen(draft);
            }}
            renderEmptyState={() => <p className="cl-mail-list-empty">{t("mail-no-drafts")}</p>}
          >
            {all.map((d) => {
              const to = [...d.mail.to, ...d.mail.cc, ...d.mail.bcc].map((p) => person(p).name);
              const toText = to.length === 0 ? t("mail-no-recipients") : t("mail-to", { who: words.list(to) });
              const subject = d.mail.subject === "" ? t("mail-no-subject") : d.mail.subject;
              return (
                <GridListItem key={d.id} id={d.id} textValue={`${toText}, ${subject}`} className="cl-mail-row" data-pending={d.pending || undefined}>
                  <span className="cl-mail-row-dot" aria-hidden="true" />
                  <span className="cl-mail-row-main cl-mail-row-draft">
                    <span className="cl-mail-row-line">
                      <span className="cl-mail-row-draft-mark">{t(d.sendAt === null ? "mail-draft" : "mail-scheduled")}</span>
                      <span className="cl-mail-row-sender">{toText}</span>
                      <time className="cl-mail-row-time" dateTime={d.savedAt}>
                        {d.savedAt === "" ? "" : words.short(new Date(d.savedAt))}
                      </time>
                    </span>
                    <span className="cl-mail-row-subject">{subject}</span>
                    {d.sendAt !== null && (
                      <span className="cl-mail-row-marks">
                        <Badge tone="info" icon={Clock}>
                          {t("mail-sends-at", { when: words.when(new Date(d.sendAt)) })}
                        </Badge>
                      </span>
                    )}
                  </span>
                </GridListItem>
              );
            })}
          </GridList>
        </div>
      )}
      {onDelete !== undefined && (
        <ContextMenu at={menu?.at ?? null} onClose={() => setMenu(null)} aria-label={t("mail-draft-actions", { count: menu?.drafts.length ?? 0 })}>
          {menu !== null && draftItems(menu.drafts)}
        </ContextMenu>
      )}
      {pressed !== null && press.read(draftItems(pressed))}
      {onDelete !== undefined && (
        <Dialog
          title={t("mail-draft-delete-title", { count })}
          isOpen={deleting !== null}
          onOpenChange={(open) => {
            if (!open) setDeleting(null);
          }}
          actions={(close) => (
            <>
              <Button variant="secondary" onPress={close}>
                {t("mail-delete-cancel")}
              </Button>
              <Button
                variant="danger"
                onPress={() => {
                  if (deleting !== null) {
                    chooseNext(deleting);
                    onDelete(deleting);
                  }
                  close();
                }}
              >
                {t("mail-delete-forever")}
              </Button>
            </>
          )}
        >
          {t("mail-draft-delete-body", { count })}
        </Dialog>
      )}
    </section>
  );
}
