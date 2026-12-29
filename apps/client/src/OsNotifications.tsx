import { useEffect, useRef, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { AccountView, NotificationView, ObjectView } from "@scribant/bridge";
import { msg, useStrings, type Message } from "@scribant/ui";

import { objectName, orgName, ownName } from "./accounts.ts";
import { useIdleReporting, usePushRegistration } from "./away.ts";
import { alertFor, burstAlert, placeStep, unreadCount, type Place } from "./notifications.ts";
import { usePlatform } from "./system/useIosShell.ts";
import { useLive } from "./useLive.ts";

interface Props {
  readonly accounts: readonly AccountView[];
  /** The person clicked a notification of `account`, about `object` if it is still known. */
  readonly onOpen: (account: string, object: string | null) => void;
}

/**
 * OS notifications on the Mac (decision 0048): alerts for what the core raises in `notified`,
 * worded here and posted by the shell; the Dock badge at the count of unread notifications
 * in every org; and a click bringing Scribant forward on the notification's org, marked read.
 * It also tells each server when the person is away, and on iOS registers for push, so that
 * what alerts reaches their phone then (decision 0144). It draws nothing.
 */
export function OsNotifications({ accounts, onOpen }: Props): ReactNode {
  const t = useStrings();
  const ios = usePlatform() === "ios";
  useIdleReporting(accounts);
  usePushRegistration(accounts, ios);
  const [unread, setUnread] = useState<ReadonlyMap<string, readonly NotificationView[]>>(new Map());
  const latest = useRef({ accounts, onOpen, t, unread });
  latest.current = { accounts, onOpen, t, unread };

  useEffect(() => {
    const notified = bridge.onChange((change) => {
      if (change.kind !== "notified") {
        return;
      }
      const { accounts: all, t } = latest.current;
      // A message is put into words; a plain string is already words: a name, or an app's title.
      const words = (m: Message | string): string => (typeof m === "string" ? m : t(m));
      const account = all.find((a) => a.id === change.account);
      if (account === undefined) {
        return;
      }
      const { latest: newest, count } = change;
      void Promise.all([bridge.directory(account.id), bridge.object(account.id, newest.object)])
        .then(([directory, object]) => {
          const actor = directory?.people.find((p) => p.id === newest.actor)?.name ?? null;
          return placeOf(account.id, object).then((place) => {
            const where = place.kind === "direct" ? null : place.kind === "named" ? place.name : words(msg("object-untitled"));
            const alert = burstAlert(count, alertFor(newest, { actor, object: words(objectName(object)), place: where }), words);
            return bridge.notify(account.id, newest.id, words(alert.title), orgName(account), words(alert.body));
          });
        })
        .catch((error: unknown) => console.error("showing a notification", error));
    });
    const opened = bridge.onNotificationOpened(({ account, notification }) => {
      const about = latest.current.unread.get(account)?.find((n) => n.id === notification)?.object ?? null;
      latest.current.onOpen(account, about);
      bridge.markNotification(account, notification, true).catch((error: unknown) => console.error("marking a notification read", error));
    });
    return () => {
      void notified.then((unlisten) => unlisten());
      void opened.then((unlisten) => unlisten());
    };
  }, []);

  const ids = accounts.map((a) => a.id);
  // Each account's count by its device: on iOS the push extension counts them all with the one
  // it fetches (decision 0144).
  const counts = accounts.map((a) => ({ device: a.device, count: unreadCount([unread.get(a.id) ?? []]) }));
  const key = counts.map((c) => `${c.device}:${c.count}`).join(" ");
  const latestCounts = useRef(counts);
  latestCounts.current = counts;
  useEffect(() => {
    bridge.setBadge(latestCounts.current).catch((error: unknown) => console.error("setting the badge", error));
  }, [key]);

  return (
    <>
      {ids.map((id) => (
        <Unread
          key={id}
          account={id}
          onChange={(list) =>
            setUnread((before) => {
              const next = new Map(before);
              next.set(id, list);
              return next;
            })
          }
        />
      ))}
    </>
  );
}

/** Watches one account's notifications for the badge. */
function Unread({ account, onChange }: { readonly account: string; readonly onChange: (list: readonly NotificationView[]) => void }): ReactNode {
  const live = useLive(account, { kind: "notifications" });
  const report = useRef(onChange);
  report.current = onChange;
  const list = live.state === "ready" ? live.value : null;
  useEffect(() => {
    if (list !== null) {
      report.current(list);
    }
  }, [list]);
  // A notification about what the person has already seen is read, such as one made before
  // reading marked them, or read on a device that did not (decision 0145).
  const unseen = list === null ? "" : list.filter((n) => !n.read).map((n) => n.id).join(" ");
  useEffect(() => {
    if (unseen === "") return;
    bridge.readSeenNotifications(account).catch((error: unknown) => console.error("reading notifications already seen", error));
  }, [account, unseen]);
  return null;
}

/** The most containers looked through for a name: a message's conversation, a comment's issue. */
const PLACE_DEPTH = 3;

/**
 * Where a notification about `object` is: the nearest of it and its containers with a name, as
 * this device holds them (decision 0048: "in Roadmap"). A message has none: its channel's is it.
 */
async function placeOf(account: string, object: ObjectView | null): Promise<Place> {
  let step = placeStep(object, ownName);
  for (let i = 0; i < PLACE_DEPTH && step.kind === "up"; i++) {
    step = placeStep(await bridge.object(account, step.parent), ownName);
  }
  return step.kind === "up" ? { kind: "nameless" } : step;
}
