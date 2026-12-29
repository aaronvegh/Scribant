/**
 * What can be done to a message, under a finger (Phase 3, decision 0120): a long press raises a
 * sheet from the foot of the screen, with the quick reactions across its top and every action
 * of the Mac's toolbar and menu (decision 0057) below, each in a row a thumb can hit. A first
 * draft for the mockups: reminders offer "Remind me" alone, and choosing when comes with Chat's
 * step.
 */

import { Bell, BellOff, Bookmark, BookmarkMinus, Link, MailWarning, MessageSquareReply, Pencil, Pin, PinOff, SmilePlus, Trash2, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";

import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { QUICK_REACTIONS } from "./MessageActions.tsx";
import type { ChatMessage, MessageAbilities, MessageHandlers } from "./types.ts";

import "./message-sheet.css";

export interface MessageSheetProps {
  readonly message: ChatMessage;
  readonly can: MessageAbilities;
  readonly on: MessageHandlers;
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** Opens the emoji picker, for a reaction that is not one of the quick ones. */
  readonly onPickEmoji: () => void;
}

interface Row {
  readonly id: string;
  readonly icon: LucideIcon;
  readonly label: string;
  readonly run: () => void;
  readonly danger?: boolean;
}

export function MessageSheet({ message, can, on, isOpen, onOpenChange, onPickEmoji }: MessageSheetProps): ReactNode {
  const t = useStrings();
  const mine = (emoji: string): boolean => message.reactions.some((r) => r.emoji === emoji && r.mine);
  const rows: Row[] = [];
  if (can.reply && on.onOpenThread !== undefined) rows.push({ id: "reply", icon: MessageSquareReply, label: t("chat-reply-in-thread"), run: on.onOpenThread });
  if (can.edit) rows.push({ id: "edit", icon: Pencil, label: t("chat-edit"), run: on.onEdit });
  if (can.pin) rows.push({ id: "pin", icon: message.pinned ? PinOff : Pin, label: t(message.pinned ? "chat-unpin" : "chat-pin"), run: () => on.onPin(!message.pinned) });
  rows.push({ id: "save", icon: message.saved ? BookmarkMinus : Bookmark, label: t(message.saved ? "chat-unsave" : "chat-save"), run: () => on.onSave(!message.saved) });
  rows.push(
    message.reminder === null
      ? { id: "remind", icon: Bell, label: t("chat-remind-me"), run: () => on.onRemind(new Date()) }
      : { id: "remind", icon: BellOff, label: t("chat-remove-reminder"), run: () => on.onRemind(null) },
  );
  if (on.onMarkUnread !== undefined) rows.push({ id: "unread", icon: MailWarning, label: t("chat-mark-unread"), run: on.onMarkUnread });
  rows.push({ id: "link", icon: Link, label: t("chat-copy-link"), run: on.onCopyLink });
  if (can.delete) rows.push({ id: "delete", icon: Trash2, label: t("chat-delete"), run: on.onDelete, danger: true });

  return (
    <Sheet title={t("chat-message-actions")} isOpen={isOpen} onOpenChange={onOpenChange}>
      {(close) => (
        <div className="cl-message-sheet">
          {can.react && (
            <div className="cl-message-sheet-reactions" role="group" aria-label={t("chat-add-reaction")}>
              {QUICK_REACTIONS.map((emoji) => (
                <AriaButton
                  key={emoji}
                  className="cl-message-sheet-reaction"
                  aria-label={t(mine(emoji) ? "chat-unreact-with" : "chat-react-with", { emoji })}
                  aria-pressed={mine(emoji)}
                  onPress={() => {
                    on.onReact(emoji, !mine(emoji));
                    close();
                  }}
                >
                  {emoji}
                </AriaButton>
              ))}
              <AriaButton
                className="cl-message-sheet-reaction"
                aria-label={t("chat-add-reaction")}
                onPress={() => {
                  close();
                  onPickEmoji();
                }}
              >
                <SmilePlus className="cl-message-sheet-icon" aria-hidden="true" focusable="false" />
              </AriaButton>
            </div>
          )}
          <div className="cl-message-sheet-rows">
            {rows.map((row) => (
              <AriaButton
                key={row.id}
                className="cl-message-sheet-row"
                data-danger={row.danger || undefined}
                onPress={() => {
                  close();
                  row.run();
                }}
              >
                <row.icon className="cl-message-sheet-icon" aria-hidden="true" focusable="false" />
                <span>{row.label}</span>
              </AriaButton>
            ))}
          </div>
        </div>
      )}
    </Sheet>
  );
}
