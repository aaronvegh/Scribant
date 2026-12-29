/**
 * A message window (MessageApp.tsx) as data: its address, its label, and what the menu bar's
 * Mail commands do to its conversation.
 */

import type { ConversationActions } from "./Conversation.tsx";

/** The window's address: `message.html#account=…&conversation=…`, with `&mailbox=…` if it was read in one. */
export function messageAddress(hash: string): { readonly account: string; readonly conversation: string; readonly mailbox: string | null } | null {
  const params = new URLSearchParams(hash.replace(/^#/, ""));
  const account = params.get("account");
  const conversation = params.get("conversation");
  if (account === null || conversation === null || account === "" || conversation === "") return null;
  const mailbox = params.get("mailbox");
  return { account, conversation, mailbox: mailbox === null || mailbox === "" ? null : mailbox };
}

/** What the menu bar's Mail commands do to the conversation, by command id. */
export function runCommand(id: string, actions: ConversationActions, write: () => void): boolean {
  switch (id) {
    case "new":
      write();
      return true;
    case "reply":
      actions.reply(false);
      return true;
    case "reply-all":
      actions.reply(true);
      return true;
    case "forward":
      actions.forward();
      return true;
    case "archive":
      actions.archive();
      return true;
    case "unread":
      actions.markUnread();
      return true;
    case "star":
      actions.star();
      return true;
    default:
      return false;
  }
}

/** A message window's label, as the Rust shell names it. */
export function messageWindow(conversation: string): string {
  return `message-${conversation}`;
}

/** Whether `label` names a message window. */
export function isMessageWindow(label: string | null): boolean {
  return label?.startsWith("message-") === true;
}

/**
 * The items to mark read as an open conversation shows them: each one unread when it is first
 * shown, as it opens or as it arrives. `shown` notes every item as it is seen, so that one
 * marked unread while the conversation is open stays unread, whether it was unread or read when
 * the conversation opened.
 */
export function readOnShowing(items: readonly { readonly id: string; readonly read: boolean }[], shown: Set<string>): string[] {
  const unread: string[] = [];
  for (const item of items) {
    if (shown.has(item.id)) continue;
    shown.add(item.id);
    if (!item.read) unread.push(item.id);
  }
  return unread;
}
