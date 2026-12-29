/**
 * Writing mail, wherever a conversation is read: in Mail's reading pane, or in a message window
 * of its own. Replies and forwards are worked out here, and each opens in a compose window
 * (decision 0075).
 */

import { useCallback, useMemo } from "react";
import * as bridge from "@scribant/bridge";
import type { DirectoryView, JsonValue, MailSettings } from "@scribant/bridge";
import { emptyMail, useStrings, type Composed, type Mailbox, type MailItem, type MailNavigationData } from "@scribant/ui";

import { objectLink } from "../chat/logic.ts";
import { composed } from "./environment.ts";

/** Mail to write in a compose window (decision 0075). */
export interface Writing {
  readonly title: string;
  /** The draft's id, if it is one already; otherwise one is made for the window. */
  readonly id: string | null;
  readonly mail: Composed;
  readonly sendAt: string | null;
}

/** Everything but `mine`, without repeats, in order. */
function others(ids: readonly string[], mine: ReadonlySet<string>): string[] {
  return [...new Set(ids)].filter((p) => !mine.has(p));
}

/** What a reply needs of the item it answers. */
export type Answered = Pick<MailItem, "id" | "from" | "to" | "cc" | "subject">;

/** What a forward needs of the item it passes on. */
export interface Forwarded {
  readonly id: string;
  readonly subject: string;
  readonly body: Record<string, unknown> | null;
  readonly attachments: readonly { readonly id: string; readonly restricted: boolean }[];
}

/** A forward of `item`, from `from`: it carries the original's files, as mail does (decision 0077), those the reader can see. */
export function forwarding(item: Forwarded, from: string | null, subject: string): Composed {
  return {
    ...emptyMail(),
    from,
    subject,
    forwarded: item.id,
    body: item.body,
    attachments: item.attachments.filter((a) => !a.restricted).map((a) => a.id),
  };
}

/** A paragraph linking to a mail item by its subject: what Discuss in Chat starts with. */
export function linkTo(item: MailItem, subject: string): JsonValue {
  return {
    type: "doc",
    content: [{ type: "paragraph", content: [{ type: "text", text: subject, marks: [{ type: "link", attrs: { href: objectLink(item.id) } }] }] }],
  };
}

/**
 * The people to discuss `item` with in Chat: those on it, but not the user. A mailbox stands
 * for its person; groups and shared inboxes have no one person to message.
 */
export function discussWith(item: MailItem, directory: DirectoryView | null, me: string): string[] {
  const person = (p: string): string | null => {
    if (directory?.people.some((x) => x.id === p) === true) return p;
    return directory?.mailboxes.find((m) => m.audience === p)?.user ?? null;
  };
  return [...new Set([item.from, item.author, ...item.to, ...item.cc].map(person))].filter((p): p is string => p !== null && p !== me);
}

export interface WritingInput {
  readonly account: string;
  readonly me: string;
  readonly navigation: MailNavigationData | null;
  readonly settings: MailSettings | null;
  /** The mailbox mail is read in, which a reply is sent from; else the user's own. */
  readonly mailbox: Mailbox | null;
  readonly fail: (error: unknown) => void;
}

export interface WritingTools {
  /** The principals that are the user, through which mail reaches them. */
  readonly mine: ReadonlySet<string>;
  /** Opens a compose window on a draft, or on new mail kept as a draft first. */
  readonly begin: (writing: Writing) => void;
  /** Opens a compose window on new mail, from the mailbox mail is read in, with its signature. */
  readonly write: () => void;
  /** "Re: Q4 roadmap", not "Re: Re: Q4 roadmap". */
  readonly subjectWith: (kind: "re" | "fwd", subject: string) => string;
  /** A reply to `item`, from the mailbox it was read in: to its sender, or all of it. */
  readonly replyTo: (item: Answered, all: boolean) => Composed;
}

export function useWriting({ account, me, navigation, settings, mailbox, fail }: WritingInput): WritingTools {
  const t = useStrings();
  const own = navigation?.mailboxes.find((m) => m.own) ?? null;
  const mine = useMemo(() => new Set([me, ...(navigation?.mailboxes ?? []).map((m) => m.audience)]), [me, navigation]);

  /**
   * The draft is what the compose window shows, and what keeps the mail if the app stops
   * (decision 0075).
   */
  const begin = useCallback(
    (w: Writing): void => {
      void (async () => {
        const draft = w.id ?? (await bridge.saveMailDraft(account, null, composed(w.mail), w.sendAt));
        await bridge.openCompose(account, draft, w.id === null, w.title);
      })().catch(fail);
    },
    [account, fail],
  );

  // The mailboxes the user sends from: the one mail is read in first, if there is one.
  const senders: readonly Mailbox[] = useMemo(() => {
    const all = navigation?.mailboxes ?? [];
    return mailbox === null ? all : [mailbox, ...all.filter((m) => m.id !== mailbox.id)];
  }, [navigation, mailbox]);
  const signatureFor = (box: string | null): Record<string, unknown> | null => {
    const sender = senders.find((m) => m.id === box) ?? senders[0];
    const signature = settings?.signatures.find((s) => s.mailbox === sender?.id);
    if (signature === undefined) return null;
    const content = (signature.body as { content?: unknown[] }).content ?? [];
    return { type: "doc", content: [{ type: "paragraph" }, { type: "paragraph" }, ...content] };
  };

  const write = (): void => {
    const from = senders[0]?.id ?? null;
    begin({ title: t("mail-app-new"), id: null, mail: { ...emptyMail(), from, body: signatureFor(from) }, sendAt: null });
  };
  const subjectWith = (kind: "re" | "fwd", subject: string): string => {
    const prefix = (kind === "re" ? t("mail-app-re-prefix") : t("mail-app-fwd-prefix")).toLocaleLowerCase();
    if (subject.toLocaleLowerCase().startsWith(prefix)) return subject;
    return kind === "re" ? t("mail-app-re", { subject }) : t("mail-app-fwd", { subject });
  };
  const replyTo = (item: Answered, all: boolean): Composed => {
    const from = mailbox?.id ?? own?.id ?? null;
    const sentByMe = mine.has(item.from);
    const to = sentByMe ? [...item.to] : others([item.from, ...(all ? item.to : [])], mine);
    return {
      ...emptyMail(),
      from,
      to: sentByMe ? to : to.length === 0 ? [item.from] : to,
      cc: all ? others(item.cc, mine) : [],
      subject: subjectWith("re", item.subject),
      replyTo: item.id,
    };
  };
  return { mine, begin, write, subjectWith, replyTo };
}
