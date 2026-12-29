/**
 * Chat's data as its components take it: the shapes of `@scribant/bridge`'s views, which the
 * app passes straight through, written here so that the component library does not depend on
 * the bridge.
 */

import type { Attachment } from "../attachments/types.ts";

export interface ChatReaction {
  readonly emoji: string;
  /** Who reacted, by id, first first. */
  readonly people: readonly string[];
  readonly mine: boolean;
}

export interface ChatMessage {
  readonly id: string;
  /** Who wrote it, or for a notice, who made it happen. */
  readonly author: string;
  readonly createdAt: string;
  /** The version the server last sent; 0 while it is being posted. */
  readonly version: number;
  readonly edited: boolean;
  /** Its rich text; none for a notice. */
  readonly body: Record<string, unknown> | null;
  /** The files it attaches (decision 0076). */
  readonly attachments: readonly Attachment[];
  readonly alsoInChannel: boolean;
  /** For a system notice, what happened: `joined`, `renamed`, and so on. */
  readonly notice: string | null;
  readonly noticeSubject: string | null;
  readonly noticeText: string | null;
  readonly replies: number;
  readonly lastReplyAt: string | null;
  readonly repliers: readonly string[];
  /** How many replies in its thread are about the user and unread; opening the thread reads them. */
  readonly threadMentions: number;
  readonly reactions: readonly ChatReaction[];
  readonly pinned: boolean;
  /** Whether one of the user's changes to it is not final yet. */
  readonly pending: boolean;
  /** For a post Chat refused, why; the app words it. */
  readonly refused: object | null;
  /** When the user asked to be reminded of it. */
  readonly reminder: string | null;
  readonly saved: boolean;
}

export interface ChatDraft {
  readonly body: Record<string, unknown>;
  /** The files it attaches. */
  readonly attachments: readonly Attachment[];
  readonly sendAt: string | null;
  readonly sendId: string | null;
  readonly pending: boolean;
}

export interface ChatConversation {
  readonly id: string;
  /** `open`, `private`, `announcement`, or `direct`. */
  readonly kind: string;
  readonly name: string | null;
  readonly topic: string | null;
  readonly space: string | null;
  readonly spaceName: string | null;
  /** A direct conversation's people other than the user. */
  readonly participants: readonly string[];
  readonly joined: boolean;
  readonly starred: boolean;
  readonly archived: boolean;
  readonly unread: number;
  readonly mentions: number;
  readonly readThrough: string | null;
  readonly lastMessageAt: string | null;
  readonly pending: boolean;
}

export interface ChatSpace {
  readonly id: string;
  readonly name: string;
  readonly channels: readonly ChatConversation[];
}

export interface ChatList {
  readonly starred: readonly ChatConversation[];
  readonly spaces: readonly ChatSpace[];
  readonly direct: readonly ChatConversation[];
  readonly others: readonly ChatConversation[];
}

/** What the user may do to a message. */
export interface MessageAbilities {
  readonly react: boolean;
  readonly reply: boolean;
  readonly edit: boolean;
  readonly delete: boolean;
  readonly pin: boolean;
}

/** What the user does to a message. */
export interface MessageHandlers {
  readonly onReact: (emoji: string, on: boolean) => void;
  readonly onOpenThread?: () => void;
  readonly onEdit: () => void;
  readonly onDelete: () => void;
  readonly onPin: (on: boolean) => void;
  readonly onSave: (on: boolean) => void;
  readonly onRemind: (at: Date | null) => void;
  readonly onCopyLink: () => void;
  readonly onMarkUnread?: () => void;
  readonly onDiscard: () => void;
}
