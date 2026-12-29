/**
 * OS notifications (decision 0048): the words of an alert for what the core raised in
 * `notified`, in the person's language. The core decides what alerts (decision 0033); the Rust
 * shell posts it.
 */

import type { NotificationView, ObjectView } from "@scribant/bridge";
import { msg, type Message } from "@scribant/ui/strings";

export interface Alert {
  readonly title: Message | string;
  readonly body: Message | string;
}

/** What the alert's words need from the account: who did it, and what it is about. */
export interface AlertContext {
  /** The actor's name, or none if they are not in the directory the person can see. */
  readonly actor: string | null;
  /** The object's name, already in words. */
  readonly object: string;
  /**
   * Where it is, already in words: the nearest of the object and its containers with a name, as
   * a message's channel (decision 0048: "in Roadmap"). `null` in a direct conversation, which
   * has no name to give.
   */
  readonly place: string | null;
}

/** The type of a direct conversation, named by who is in it, not by a name of its own. */
const DIRECT = "coldline.chat.direct";

/** Where a notification is: a name, a direct conversation, or nowhere with a name. */
export type Place = { readonly kind: "named"; readonly name: string } | { readonly kind: "direct" } | { readonly kind: "nameless" };

/** Where `object` is, or the container to look at next; nameless if it is not known here. */
export function placeStep(object: ObjectView | null, name: (object: ObjectView) => string | null): Place | { readonly kind: "up"; readonly parent: string } {
  if (object === null) return { kind: "nameless" };
  if (object.typeName === DIRECT) return { kind: "direct" };
  const named = name(object);
  if (named !== null) return { kind: "named", name: named };
  return object.parent === null ? { kind: "nameless" } : { kind: "up", parent: object.parent };
}

/** Where it is, under the alert's title; nothing in a direct conversation, whose title says it all. */
function inPlace(context: AlertContext): Message | string {
  return context.place === null ? "" : msg("notify-in", { object: context.place });
}

/** One notification's alert. An app's title and text are its own words, shown as they are. */
export function alertFor(notification: NotificationView, context: AlertContext): Alert {
  const actor = context.actor ?? null;
  switch (notification.trigger) {
    case "mention":
      return {
        title: actor === null ? msg("notify-mention-someone") : msg("notify-mention", { actor }),
        body: inPlace(context),
      };
    case "share":
      return {
        title: actor === null ? msg("notify-share-someone") : msg("notify-share", { actor }),
        body: context.object,
      };
    case "message":
      return {
        title: actor === null ? msg("notify-message-someone") : msg("notify-message", { actor }),
        body: inPlace(context),
      };
    case "reply":
      return {
        title: actor === null ? msg("notify-reply-someone") : msg("notify-reply", { actor }),
        body: inPlace(context),
      };
    case "activity":
      return {
        title: actor === null ? msg("notify-activity-someone") : msg("notify-activity", { actor }),
        body: inPlace(context),
      };
    case "mail":
      return {
        title: actor === null ? msg("notify-mail-someone") : msg("notify-mail", { actor }),
        body: context.object,
      };
    case "reminder":
      return { title: msg("notify-reminder"), body: context.object };
    case "not_sent":
      return { title: msg("notify-not-sent"), body: context.place === null ? msg("notify-not-sent-kept-direct") : msg("notify-not-sent-kept", { object: context.place }) };
    case "app":
      return {
        title: notification.title ?? msg("notify-app"),
        body: notification.text ?? context.object,
      };
    default:
      return { title: msg("notify-other"), body: context.object };
  }
}

/** The alert for a burst: one alert saying how many, with the newest's words under it. */
export function burstAlert(count: number, newest: Alert, words: (m: Message | string) => string): Alert {
  if (count <= 1) {
    return newest;
  }
  return { title: msg("notify-several", { count }), body: words(newest.title) };
}

/** The Dock badge: unread notifications across every org. */
export function unreadCount(lists: Iterable<readonly NotificationView[]>): number {
  let count = 0;
  for (const list of lists) {
    count += list.filter((n) => !n.read).length;
  }
  return count;
}
