/**
 * Chat's screen (spec 9.6, `focus-chat.png`): in a wide column, its navigation as a pane on
 * the left, the conversation, and a thread on the right when one is open. In a column narrower
 * than 900 px an open thread takes the conversation's place. In one narrower than 700 px, the
 * navigation is the column title's panel, which the app gives the shell with [`CHAT_NAV_PANE`]:
 * an iPad held upright keeps the pane (decision 0120).
 */

import { createContext, useContext, type ReactNode } from "react";

import { useStrings } from "../l10n/Strings.tsx";
import { useColumn, useStacked } from "../shell/Column.tsx";
import { useChat } from "./environment.tsx";
import { useWords } from "./words.ts";

import "./chat-layout.css";

export interface ChatLayoutProps {
  /** The navigation, shown as a pane when the column is wide. */
  readonly nav: ReactNode;
  /** The conversation: its header, messages and composer. */
  readonly conversation: ReactNode;
  /** An open thread, if any. */
  readonly thread?: ReactNode;
}

/** The column width from which Chat shows its navigation as a pane. */
export const CHAT_NAV_PANE = 700;

/** Whether Chat is laid out for a narrow column, for the header and thread inside it. */
const NarrowContext = createContext(false);

/** Whether the Chat layout around this is narrow; false outside one. */
export function useChatNarrow(): boolean {
  const stacked = useStacked();
  return useContext(NarrowContext) || stacked;
}

export function ChatLayout({ nav, conversation, thread }: ChatLayoutProps): ReactNode {
  const { narrow, width } = useColumn();
  if (narrow && width >= CHAT_NAV_PANE) {
    return (
      <NarrowContext.Provider value>
        <div className="cl-chat">
          <div className="cl-chat-nav">{nav}</div>
          <div className="cl-chat-main">{thread ?? conversation}</div>
        </div>
      </NarrowContext.Provider>
    );
  }
  if (narrow) {
    return (
      <NarrowContext.Provider value>
        <div className="cl-chat cl-chat-narrow">{thread ?? conversation}</div>
      </NarrowContext.Provider>
    );
  }
  return (
    <div className="cl-chat" data-thread={thread !== undefined || undefined}>
      <div className="cl-chat-nav">{nav}</div>
      <div className="cl-chat-main">{conversation}</div>
      {thread !== undefined && <div className="cl-chat-thread">{thread}</div>}
    </div>
  );
}

export interface ConversationPaneProps {
  readonly header?: ReactNode;
  readonly messages: ReactNode;
  /** The composer, or what stands in its place: Join, or why the person cannot post. */
  readonly composer: ReactNode;
  /** The names of who is typing here. */
  readonly typing?: readonly string[];
}

/** A conversation: its header, its messages, and at the foot the composer with who is typing
 * beneath it, so that the messages run down to the composer. */
export function ConversationPane({ header, messages, composer, typing = [] }: ConversationPaneProps): ReactNode {
  return (
    <section className="cl-conversation">
      {header}
      {messages}
      <div className="cl-conversation-foot">
        {composer}
        <TypingLine names={typing} />
      </div>
    </section>
  );
}

/** "Jonas Weber is typing…", kept in place when nobody is, so the composer does not jump. */
export function TypingLine({ names }: { readonly names: readonly string[] }): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useWords(now());
  return (
    <div className="cl-typing" aria-live="polite">
      {names.length > 0 && t("chat-typing", { who: words.list(names), count: names.length })}
    </div>
  );
}

export interface PostingBarProps {
  /** Why the person cannot post here, or what they can do. */
  readonly children: ReactNode;
  /** A button: Join. */
  readonly action?: ReactNode;
}

/** In the composer's place: a channel not joined, archived, or for announcements. */
export function PostingBar({ children, action }: PostingBarProps): ReactNode {
  return (
    <div className="cl-posting-bar" role="status">
      <span className="cl-posting-bar-text">{children}</span>
      {action}
    </div>
  );
}

/** What the conversation area shows before one is chosen, or while it loads. */
export function ChatPlaceholder({ children }: { readonly children: ReactNode }): ReactNode {
  return <div className="cl-chat-placeholder">{children}</div>;
}
