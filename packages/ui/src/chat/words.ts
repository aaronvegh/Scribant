/**
 * Chat's times and names in words, through the person's language: "9:02", "Yesterday 17:40",
 * "today at 9:00", "Jonas Weber and Maya Chen".
 */

import { useLocale } from "react-aria";

import { useStrings } from "../l10n/Strings.tsx";
import { dayName, daysFrom } from "./when.ts";

export interface Words {
  /** A message's time: the time today, else its day too. */
  readonly stamp: (at: Date) => string;
  /** The time alone. */
  readonly time: (at: Date) => string;
  /** The hour and minute alone, without "AM" or "PM": "10:05", for the narrow gutter beside a message. */
  readonly clock: (at: Date) => string;
  /** A day's heading: "Today", "Yesterday", or its date. */
  readonly day: (at: Date) => string;
  /** When something will happen: "today at 9:00", "tomorrow at 9:00", "Mon 23 Nov at 9:00". */
  readonly when: (at: Date) => string;
  /** Names as a list: "Jonas, Maya and Priya". */
  readonly list: (names: readonly string[]) => string;
}

export function useWords(now: Date): Words {
  const t = useStrings();
  const { locale } = useLocale();
  const time = new Intl.DateTimeFormat(locale, { hour: "numeric", minute: "2-digit" });
  const weekday = new Intl.DateTimeFormat(locale, { weekday: "short" });
  const date = new Intl.DateTimeFormat(locale, { weekday: "short", day: "numeric", month: "short" });
  const longDate = new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long" });
  const yearDate = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric" });
  const list = new Intl.ListFormat(locale, { style: "long", type: "conjunction" });
  const sameYear = (at: Date) => at.getFullYear() === now.getFullYear();

  return {
    time: (at) => time.format(at),
    clock: (at) =>
      time
        .formatToParts(at)
        .filter((part) => part.type !== "dayPeriod")
        .map((part) => part.value)
        .join("")
        .trim(),
    stamp: (at) => {
      const days = daysFrom(now, at);
      if (days === 0) return time.format(at);
      if (days === -1) return t("chat-yesterday-at", { time: time.format(at) });
      if (days > -7 && days < 0) return `${weekday.format(at)} ${time.format(at)}`;
      return `${sameYear(at) ? date.format(at) : yearDate.format(at)} ${time.format(at)}`;
    },
    day: (at) => {
      const name = dayName(now, at);
      if (name === "today") return t("chat-day-today");
      if (name === "yesterday") return t("chat-day-yesterday");
      return sameYear(at) ? longDate.format(at) : yearDate.format(at);
    },
    when: (at) => t("chat-when", { day: dayName(now, at), date: date.format(at), time: time.format(at) }),
    list: (names) => list.format(names),
  };
}
