/** Where Mail is: which mailbox and list, as keys for the navigation and the list's chooser. */

import type { MailFolder, MailPlace } from "./types.ts";

/** A list as a key: `inbox`, `folder:<id>`. */
export function folderKey(folder: MailFolder): string {
  return folder.kind === "folder" || folder.kind === "label" ? `${folder.kind}:${folder.id}` : folder.kind;
}

/** The list a key names, if it names one. */
export function folderOf(key: string): MailFolder | null {
  const [kind, id] = key.split(":");
  switch (kind) {
    case "inbox":
    case "sent":
    case "archive":
    case "trash":
    case "starred":
      return { kind };
    case "folder":
    case "label":
      return id === undefined || id === "" ? null : { kind, id };
    default:
      return null;
  }
}

/** Whether two places are the same. */
export function samePlace(a: MailPlace | null, b: MailPlace | null): boolean {
  if (a === null || b === null) return a === b;
  if (a.kind === "drafts" || b.kind === "drafts") return a.kind === b.kind;
  return a.mailbox === b.mailbox && folderKey(a.folder) === folderKey(b.folder);
}

/**
 * Whether conversations dragged from a list of the user's own mailbox may be dropped on `place`:
 * one of its lists that they can be filed in or labelled with. Starred and Sent are what the
 * mail is, not where it is, and Drafts holds no mail.
 */
export function droppable(place: MailPlace, own: string | null): boolean {
  if (place.kind !== "mailbox" || place.mailbox !== own) return false;
  return ["inbox", "archive", "trash", "folder", "label"].includes(place.folder.kind);
}
