/**
 * What can be done to a message (decision 0057's UI, Aaron's choice): a toolbar at its top
 * corner, shown on hover or keyboard focus, with three quick reactions, the emoji picker, reply
 * in thread, and ••• for the rest. Right-click and a long press open the same menu; under iOS's
 * shell a long press opens the system's own, with the same items (decision 0133).
 */

import { Bell, BellOff, Bookmark, BookmarkMinus, Link, MailWarning, MessageSquareReply, MoreHorizontal, Pencil, Pin, PinOff, SmilePlus, Trash2 } from "lucide-react";
import { useState, type ReactNode, type RefObject } from "react";
import { Button as AriaButton, DialogTrigger } from "react-aria-components";

import { Button } from "../button/Button.tsx";
import { Dialog } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Menu, MenuItem, MenuSeparator, MenuTrigger, Submenu } from "../menu/Menu.tsx";
import type { PressMenu } from "../menu/PressMenu.tsx";
import { Popover } from "../popover/Popover.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { EmojiPicker } from "./EmojiPicker.tsx";
import { useChat } from "./environment.tsx";
import type { ChatMessage, MessageAbilities, MessageHandlers } from "./types.ts";
import { reminderPresets } from "./when.ts";
import { WhenDialog } from "./WhenDialog.tsx";
import { useWords } from "./words.ts";

/** The quick reactions. */
export const QUICK_REACTIONS = ["👍", "👀", "✅"] as const;

export interface MessageActionsProps {
  readonly message: ChatMessage;
  readonly can: MessageAbilities;
  readonly on: MessageHandlers;
  /** Whether the ••• menu is open: right-click and a long press open it too. */
  readonly menuOpen: boolean;
  readonly onMenuOpenChange: (open: boolean) => void;
  readonly recentEmoji?: readonly string[];
  readonly moreRef?: RefObject<HTMLButtonElement | null>;
  /** Under iOS's shell, the long press's menu, which reads the same items (decision 0133). */
  readonly press?: PressMenu;
}

export function MessageActions({ message, can, on, menuOpen, onMenuOpenChange, recentEmoji, moreRef, press }: MessageActionsProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useWords(now());
  const [custom, setCustom] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const presets = reminderPresets(now());
  const presetWords = {
    in20: t("when-in-minutes", { minutes: 20 }),
    in60: t("when-in-an-hour"),
    tomorrow: t("when-tomorrow-at", { time: words.time(presets[2]?.at ?? now()) }),
    nextWeek: t("when-next-week"),
  } as const;
  const mine = (emoji: string) => message.reactions.some((r) => r.emoji === emoji && r.mine);
  // The same items in the ••• menu and, under iOS's shell, in the system's own menu (decision
  // 0133).
  const items = (
    <>
      {can.edit && (
        <MenuItem icon={Pencil} onAction={on.onEdit}>
          {t("chat-edit")}
        </MenuItem>
      )}
      {can.pin && (
        <MenuItem icon={message.pinned ? PinOff : Pin} onAction={() => on.onPin(!message.pinned)}>
          {t(message.pinned ? "chat-unpin" : "chat-pin")}
        </MenuItem>
      )}
      <MenuItem icon={message.saved ? BookmarkMinus : Bookmark} onAction={() => on.onSave(!message.saved)}>
        {t(message.saved ? "chat-unsave" : "chat-save")}
      </MenuItem>
      <Submenu label={t("chat-remind-me")} icon={Bell}>
        {presets.map((preset) => (
          <MenuItem key={preset.id} id={preset.id} onAction={() => on.onRemind(preset.at)}>
            {presetWords[preset.id as keyof typeof presetWords]}
          </MenuItem>
        ))}
        <MenuItem id="custom" onAction={() => setCustom(true)}>
          {t("when-custom")}
        </MenuItem>
      </Submenu>
      {message.reminder !== null && (
        <MenuItem icon={BellOff} onAction={() => on.onRemind(null)}>
          {t("chat-remove-reminder")}
        </MenuItem>
      )}
      {on.onMarkUnread !== undefined && (
        <MenuItem icon={MailWarning} onAction={on.onMarkUnread}>
          {t("chat-mark-unread")}
        </MenuItem>
      )}
      <MenuItem icon={Link} onAction={on.onCopyLink}>
        {t("chat-copy-link")}
      </MenuItem>
      {can.delete && <MenuSeparator />}
      {can.delete && (
        <MenuItem icon={Trash2} variant="danger" onAction={() => setDeleting(true)}>
          {t("chat-delete")}
        </MenuItem>
      )}
    </>
  );

  return (
    <div className="cl-message-actions" role="toolbar" aria-label={t("chat-message-actions")} data-open={menuOpen || undefined}>
      {can.react &&
        QUICK_REACTIONS.map((emoji) => (
          <Tooltip key={emoji} content={t(mine(emoji) ? "chat-unreact-with" : "chat-react-with", { emoji })}>
            <AriaButton className="cl-message-action" aria-pressed={mine(emoji)} onPress={() => on.onReact(emoji, !mine(emoji))}>
              <span className="cl-message-action-emoji">{emoji}</span>
            </AriaButton>
          </Tooltip>
        ))}
      {can.react && (
        <DialogTrigger>
          <Tooltip content={t("chat-add-reaction")}>
            <AriaButton className="cl-message-action" aria-label={t("chat-add-reaction")}>
              <SmilePlus className="cl-message-action-icon" aria-hidden="true" focusable="false" />
            </AriaButton>
          </Tooltip>
          <Popover aria-label={t("chat-add-reaction")} placement="bottom end">
            {(close) => (
              <EmojiPicker
                {...(recentEmoji === undefined ? {} : { recent: recentEmoji })}
                onPick={(emoji) => {
                  close();
                  on.onReact(emoji, !mine(emoji));
                }}
              />
            )}
          </Popover>
        </DialogTrigger>
      )}
      {can.reply && on.onOpenThread !== undefined && (
        <Tooltip content={t("chat-reply-in-thread")}>
          <AriaButton className="cl-message-action" aria-label={t("chat-reply-in-thread")} onPress={on.onOpenThread}>
            <MessageSquareReply className="cl-message-action-icon" aria-hidden="true" focusable="false" />
          </AriaButton>
        </Tooltip>
      )}
      <MenuTrigger isOpen={menuOpen} onOpenChange={onMenuOpenChange}>
        <Tooltip content={t("chat-more-actions")}>
          <AriaButton ref={moreRef} className="cl-message-action" aria-label={t("chat-more-actions")}>
            <MoreHorizontal className="cl-message-action-icon" aria-hidden="true" focusable="false" />
          </AriaButton>
        </Tooltip>
        <Menu aria-label={t("chat-more-actions")}>
          {items}
        </Menu>
      </MenuTrigger>

      {press?.read(
        <>
          {/* Under a finger there is no toolbar: replying in the thread leads the menu. */}
          {can.reply && on.onOpenThread !== undefined && (
            <>
              <MenuItem icon={MessageSquareReply} onAction={on.onOpenThread}>
                {t("chat-reply-in-thread")}
              </MenuItem>
              <MenuSeparator />
            </>
          )}
          {items}
        </>,
      )}
      <WhenDialog
        title={t("chat-remind-me")}
        confirm={t("chat-remind-confirm")}
        isOpen={custom}
        onOpenChange={setCustom}
        initial={presets[2]?.at ?? now()}
        now={now()}
        onChoose={(at) => on.onRemind(at)}
      />
      <Dialog
        title={t("chat-delete-title")}
        isOpen={deleting}
        onOpenChange={setDeleting}
        actions={(close) => (
          <>
            <Button variant="secondary" onPress={close}>
              {t("chat-delete-cancel")}
            </Button>
            <Button
              variant="danger"
              onPress={() => {
                close();
                on.onDelete();
              }}
            >
              {t("chat-delete-confirm")}
            </Button>
          </>
        )}
      >
        {t("chat-delete-body")}
      </Dialog>
    </div>
  );
}
