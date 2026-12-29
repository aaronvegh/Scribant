/**
 * An open conversation's actions in iOS's bar (decision 0146), as the Mac's toolbar has them:
 * Archive, or Move to Inbox once it is filed, and Delete as items of the bar; the rest in its
 * "…" menu, with the folders and the labels as submenus. Reply is the box at the conversation's
 * foot; where there is none, as for mail only machines sent, Reply heads the menu, as the Mac's
 * toolbar always has it.
 */

import type { AppItem, AppMenuItem, MailNavigationData, Translate } from "@scribant/ui";

import type { ConversationActions, ReadingState } from "./Conversation.tsx";

/** The level's items and menu for the open conversation, whose state is `state`; `act` runs an action on it. */
export function conversationBar(
  state: ReadingState | null,
  nav: MailNavigationData,
  t: Translate,
  act: (run: (a: ConversationActions) => void) => void,
): { readonly items: readonly AppItem[]; readonly menu: readonly AppMenuItem[] } {
  if (state === null) return { items: [], menu: [] };
  const doing = (run: (a: ConversationActions) => void) => () => act(run);
  // Only a conversation read in a mailbox can be filed; one found in search is not.
  const items: AppItem[] = state.archivable
    ? [
        state.filed === null
          ? { id: "archive", title: t("mail-command-archive"), run: doing((a) => a.archive()) }
          : { id: "inbox", title: t("mail-command-move-to-inbox"), run: doing((a) => a.file("inbox")) },
        {
          id: "delete",
          title: t(state.filed === "trash" ? "mail-command-delete-forever" : "mail-command-delete"),
          run: doing((a) => a.delete()),
        },
      ]
    : [];
  const labelled = new Set(state.labelled);
  const menu: AppMenuItem[] = [
    ...(state.replying ? [] : [{ id: "reply", title: t("mail-command-reply"), run: doing((a) => a.reply(false)) }]),
    { id: "reply-all", title: t("mail-command-reply-all"), run: doing((a) => a.reply(true)) },
    { id: "forward", title: t("mail-command-forward"), run: doing((a) => a.forward()) },
    { id: "star", title: t(state.starred ? "mail-command-unstar" : "mail-command-star"), run: doing((a) => a.star()) },
    { id: "unread", title: t("mail-command-mark-unread"), run: doing((a) => a.markUnread()) },
  ];
  if (state.archivable && nav.folders.length > 0) {
    menu.push({
      id: "move",
      title: t("mail-command-move-to"),
      items: nav.folders.map((f) => ({
        id: `folder.${f.id}`,
        title: f.name,
        enabled: state.filed !== f.id,
        run: doing((a) => a.file(f.id)),
      })),
    });
  }
  if (nav.labels.length > 0) {
    menu.push({
      id: "labels",
      title: t("mail-command-labels"),
      items: nav.labels.map((l) => ({
        id: `label.${l.id}`,
        title: t(labelled.has(l.id) ? "mail-command-label-remove" : "mail-command-label-add", { label: l.name }),
        run: doing((a) => a.label(l.id, !labelled.has(l.id))),
      })),
    });
  }
  menu.push({ id: "discuss", title: t("mail-command-discuss"), run: doing((a) => a.discuss()) });
  return { items, menu };
}
