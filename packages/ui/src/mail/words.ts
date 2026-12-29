/**
 * Mail's times in words, through the person's language: a list's "9:48", "Yesterday", "Tue"
 * or "3 Nov"; a reading pane's "Today 9:31".
 */

import { useLocale } from "react-aria";

import { useStrings } from "../l10n/Strings.tsx";
import { useWords, type Words } from "../chat/words.ts";
import { daysFrom } from "../chat/when.ts";

export interface MailWords extends Words {
  /** A list's time: the time today, "Yesterday", the weekday this week, else the date. */
  readonly short: (at: Date) => string;
  /** A day alone: "Fri 20 Nov". */
  readonly date: (at: Date) => string;
}

export function useMailWords(now: Date): MailWords {
  const t = useStrings();
  const { locale } = useLocale();
  const words = useWords(now);
  const weekday = new Intl.DateTimeFormat(locale, { weekday: "short" });
  const date = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short" });
  const yearDate = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric" });
  const dayDate = new Intl.DateTimeFormat(locale, { weekday: "short", day: "numeric", month: "short" });
  return {
    ...words,
    short: (at) => {
      const days = daysFrom(now, at);
      if (days === 0) return words.time(at);
      if (days === -1) return t("chat-day-yesterday");
      if (days > -7 && days < 0) return weekday.format(at);
      return at.getFullYear() === now.getFullYear() ? date.format(at) : yearDate.format(at);
    },
    date: (at) => dayDate.format(at),
  };
}
