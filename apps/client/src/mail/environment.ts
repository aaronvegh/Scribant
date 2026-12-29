/**
 * What Mail's screens share, in the main window and in a compose window (decision 0075): who
 * each principal is, whom mail can be addressed to, and how a draft's saves and send are kept
 * in order.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { ContactView, DirectoryView, JsonValue } from "@scribant/bridge";
import { looksLikeAddress, personColor, useStrings, type ChatEnvironment, type Composed, type Person, type Recipient } from "@scribant/ui";

import { fileActions, type ViewFile } from "../attachments.ts";
import { linkedObject } from "../chat/logic.ts";

export interface MailEnvironmentInput {
  readonly account: string;
  readonly me: string;
  readonly directory: DirectoryView | null;
  /** Opens a `coldline:` link, in whichever app shows what it names. */
  readonly onLink: (object: string) => void;
  readonly fail: (error: unknown) => void;
  /** On iOS, shows an attached file in Docs' viewer over the app (decision 0151); none in a window of its own. */
  readonly onViewFile?: ViewFile;
}

/** Outside contacts, by id, and asking for those not known yet (decision 0100). */
export interface Contacts {
  readonly known: ReadonlyMap<string, ContactView>;
  /** Asks for the contact with this id, if it is one, soon. */
  readonly want: (id: string) => void;
}

/**
 * The outside contacts mail names (decision 0100): those asked for are fetched together, kept on
 * the device by the core, and named once they come.
 */
export function useContacts(account: string, fail: (error: unknown) => void): Contacts {
  const [known, setKnown] = useState<ReadonlyMap<string, ContactView>>(() => new Map());
  const asked = useRef(new Set<string>());
  const queued = useRef(new Set<string>());
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (queued.current.size === 0) return;
    const ids = [...queued.current];
    queued.current.clear();
    bridge
      .contacts(account, ids)
      .then((found) => {
        if (found.length === 0) return;
        setKnown((before) => {
          const next = new Map(before);
          for (const c of found) next.set(c.id, c);
          return next;
        });
      })
      .catch(fail);
  }, [round, account, fail]);
  const want = useCallback((id: string) => {
    if (asked.current.has(id)) return;
    asked.current.add(id);
    queued.current.add(id);
    // Asked while rendering: fetched after it, all at once.
    queueMicrotask(() => setRound((n) => n + 1));
  }, []);
  return useMemo(() => ({ known, want }), [known, want]);
}

/**
 * Who each principal in `directory` is: people, groups and mailboxes. A personal mailbox's
 * audience is shown as its person, with their colour. Anyone else is an outside contact from
 * `contacts`, or an email address typed in, marked outside (decision 0100); one not known yet is
 * asked for, and is `someone` until it comes.
 */
export function personIn(directory: DirectoryView | null, someone: string, contacts?: Contacts): (who: string) => Person {
  const names = new Map<string, string>();
  for (const p of directory?.people ?? []) names.set(p.id, p.name);
  for (const g of directory?.groups ?? []) names.set(g.id, g.name);
  for (const m of directory?.mailboxes ?? []) {
    names.set(m.audience, m.address !== null ? `${m.address}@` : m.user !== null ? (names.get(m.user) ?? "") : (m.name ?? ""));
  }
  return (who) => {
    const user = directory?.mailboxes.find((m) => m.audience === who)?.user ?? who;
    const name = names.get(who) || names.get(user);
    if (name !== undefined && name !== "") return { name, color: personColor(user) };
    if (looksLikeAddress(who)) return { name: who, address: who, outside: true, color: personColor(who) };
    const contact = contacts?.known.get(who);
    if (contact !== undefined) return { name: contact.name ?? contact.address, address: contact.address, outside: true, color: personColor(who) };
    contacts?.want(who);
    return { name: someone, color: personColor(user) };
  };
}

/** Names and colours for people, groups and mailboxes, and how links, images and files open. */
export function useMailEnvironment({ account, me, directory, onLink, fail, onViewFile = null }: MailEnvironmentInput): ChatEnvironment {
  const t = useStrings();
  const someone = t("mail-app-someone");
  const contacts = useContacts(account, fail);
  const person = useMemo(() => personIn(directory, someone, contacts), [directory, someone, contacts]);
  const now = useCallback(() => new Date(), []);
  return useMemo<ChatEnvironment>(
    () => ({
      me,
      person,
      imageUrl: (file) => bridge.blobUrl(account, file),
      files: fileActions(account, fail, onViewFile),
      openLink: (href) => {
        const object = linkedObject(href);
        if (object !== null) {
          onLink(object);
        } else {
          bridge.openLink(href).catch(fail);
        }
      },
      now,
    }),
    [me, person, account, onLink, fail, now, onViewFile],
  );
}

/** Everyone mail can be addressed to: people but the user, groups, and addressed mailboxes. */
export function useCandidates(directory: DirectoryView | null, me: string): readonly Recipient[] {
  return useMemo<readonly Recipient[]>(
    () => [
      ...(directory?.people ?? []).filter((p) => p.active && p.id !== me).map((p) => ({ id: p.id, name: p.name, kind: "person" as const })),
      ...(directory?.groups ?? []).map((g) => ({ id: g.id, name: g.name, kind: "group" as const })),
      ...(directory?.mailboxes ?? []).filter((m) => m.address !== null).map((m) => ({ id: m.audience, name: `${m.address}@`, kind: "mailbox" as const })),
    ],
    [directory, me],
  );
}

/**
 * One draft's saves, send and discard, run in the order asked, each with the draft's id as the
 * one before left it: so that a send while the first save is under way sends that draft, rather
 * than leaving it behind.
 */
export function useDraftSteps(onFail: (error: unknown) => void): {
  readonly reset: (id: string | null) => void;
  readonly then: (step: (id: string | null) => Promise<string | null>) => void;
} {
  const chain = useRef<Promise<string | null>>(Promise.resolve(null));
  return useMemo(
    () => ({
      reset: (id) => {
        chain.current = Promise.resolve(id);
      },
      // A step that fails leaves the draft as it was: forgetting its id would keep the next
      // save as a second draft, and send the mail as new beside the one kept.
      then: (step) => {
        chain.current = chain.current.then((id) =>
          Promise.resolve()
            .then(() => step(id))
            .catch((error: unknown) => {
              onFail(error);
              return id;
            }),
        );
      },
    }),
    [onFail],
  );
}

/** A body for the bridge: rich text is JSON. */
export function json(body: unknown): JsonValue {
  return body as JsonValue;
}

/** Mail composed for the bridge. */
export function composed(mail: Composed): bridge.Composed {
  return { ...mail, to: [...mail.to], cc: [...mail.cc], bcc: [...mail.bcc], body: mail.body === null ? null : json(mail.body) } as bridge.Composed;
}

