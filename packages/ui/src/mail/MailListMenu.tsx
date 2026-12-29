/**
 * What a right-click on a mail list's rows offers (decision 0080), as Mac mail does: for one
 * conversation, Reply, Reply all and Forward; for any, marking read or unread, starring, moving to
 * the Inbox, Archive or a folder, labels, Archive and Delete. In the Trash, Delete deletes for
 * good, after asking.
 */

import { Archive, CornerUpLeft, Forward, Inbox, Mail, MailOpen, Star, StarOff, Trash2 } from "lucide-react";
import type { ReactNode } from "react";

import { useStrings } from "../l10n/Strings.tsx";
import { MenuItem, MenuSeparator, Submenu } from "../menu/Menu.tsx";
import type { MailFolder, MailRow, MailTag } from "./types.ts";

/** What the list's actions do, to the rows they are given. */
export interface MailListActions {
  readonly onReply: (row: MailRow, all: boolean) => void;
  readonly onForward: (row: MailRow) => void;
  readonly onRead: (rows: readonly MailRow[], read: boolean) => void;
  readonly onStar: (rows: readonly MailRow[], on: boolean) => void;
  /** Files them: `inbox`, `archive` or a folder's id. */
  readonly onMove: (rows: readonly MailRow[], folder: string) => void;
  readonly onLabel: (rows: readonly MailRow[], label: string, on: boolean) => void;
  /** Moves them to the Trash; in the Trash, deletes them for good. */
  readonly onDelete: (rows: readonly MailRow[]) => void;
}

export interface MailListMenuProps {
  readonly rows: readonly MailRow[];
  /** The list they are in. */
  readonly list: MailFolder;
  readonly folders: readonly MailTag[];
  readonly labels: readonly MailTag[];
  readonly actions: MailListActions;
  /** Delete, which in the Trash asks first. */
  readonly onDelete: () => void;
  /** Archive, Move and Delete take the rows away: the list chooses what comes next. */
  readonly onRemoving: () => void;
}

/** The menu's items, for a `ContextMenu`. */
export function MailListMenu({ rows, list, folders, labels, actions, onDelete, onRemoving }: MailListMenuProps): ReactNode {
  const t = useStrings();
  const [only] = rows;
  const single = rows.length === 1 && only !== undefined;
  const unread = rows.some((r) => r.unread);
  const unstarred = rows.some((r) => !r.starred);
  const trash = list.kind === "trash";
  const move = (folder: string): void => {
    onRemoving();
    actions.onMove(rows, folder);
  };
  // A label is added unless every row has it already.
  const has = (label: string): boolean => rows.every((r) => r.labels.includes(label));

  return (
    <>
      {single && (
        <>
          <MenuItem id="reply" icon={CornerUpLeft} onAction={() => actions.onReply(only, false)}>
            {t("mail-reply")}
          </MenuItem>
          <MenuItem id="reply-all" onAction={() => actions.onReply(only, true)}>
            {t("mail-reply-all")}
          </MenuItem>
          <MenuItem id="forward" icon={Forward} onAction={() => actions.onForward(only)}>
            {t("mail-forward")}
          </MenuItem>
          <MenuSeparator />
        </>
      )}
      <MenuItem id="read" icon={unread ? MailOpen : Mail} onAction={() => actions.onRead(rows, unread)}>
        {t(unread ? "mail-mark-read" : "mail-mark-unread")}
      </MenuItem>
      <MenuItem id="star" icon={unstarred ? Star : StarOff} onAction={() => actions.onStar(rows, unstarred)}>
        {t(unstarred ? "mail-star" : "mail-unstar")}
      </MenuItem>
      <MenuSeparator />
      <Submenu label={t("mail-move-to")}>
        {list.kind !== "inbox" && (
          <MenuItem id="move:inbox" icon={Inbox} onAction={() => move("inbox")}>
            {t("mail-inbox")}
          </MenuItem>
        )}
        {list.kind !== "archive" && (
          <MenuItem id="move:archive" icon={Archive} onAction={() => move("archive")}>
            {t("mail-archive")}
          </MenuItem>
        )}
        {folders
          .filter((f) => !(list.kind === "folder" && list.id === f.id))
          .map((f) => (
            <MenuItem key={f.id} id={`move:${f.id}`} onAction={() => move(f.id)}>
              {f.name}
            </MenuItem>
          ))}
      </Submenu>
      {labels.length > 0 && (
        <Submenu label={t("mail-labels")}>
          {labels.map((l) => (
            <MenuItem key={l.id} id={`label:${l.id}`} onAction={() => actions.onLabel(rows, l.id, !has(l.id))}>
              {has(l.id) ? t("mail-label-remove", { label: l.name }) : t("mail-label-add", { label: l.name })}
            </MenuItem>
          ))}
        </Submenu>
      )}
      <MenuSeparator />
      {list.kind !== "archive" && !trash && (
        <MenuItem id="archive" icon={Archive} onAction={() => move("archive")}>
          {t("mail-archive-action")}
        </MenuItem>
      )}
      <MenuItem id="delete" icon={Trash2} variant="danger" shortcut="Backspace" onAction={onDelete}>
        {t(trash ? "mail-delete-forever-action" : "mail-delete")}
      </MenuItem>
    </>
  );
}
