/**
 * Times for Chat (spec 8.2, decision 0056): the presets offered for sending later and for
 * reminders, and how a time is put to the person, as "today", "tomorrow" or a date. Pure, so
 * that it is tested without a page; the time zone is the device's, through `Date`.
 */

/** A preset: its id, which names its words, and its time. */
export interface Preset {
  readonly id: "in20" | "in60" | "tomorrow" | "monday" | "nextWeek";
  readonly at: Date;
}

/** `days` days after `from`'s day, at `hour`:00 local time. */
function dayAt(from: Date, days: number, hour: number): Date {
  return new Date(from.getFullYear(), from.getMonth(), from.getDate() + days, hour, 0, 0, 0);
}

/** The next Monday after today, at 9:00: a week from now if today is Monday. */
function nextMonday(now: Date): Date {
  const ahead = ((8 - now.getDay()) % 7) || 7;
  return dayAt(now, ahead, 9);
}

/** What "Send later" offers: tomorrow at 9:00, and Monday at 9:00 unless that is tomorrow. */
export function sendLaterPresets(now: Date): readonly Preset[] {
  const tomorrow = dayAt(now, 1, 9);
  const monday = nextMonday(now);
  return monday.getTime() === tomorrow.getTime()
    ? [{ id: "tomorrow", at: tomorrow }]
    : [
        { id: "tomorrow", at: tomorrow },
        { id: "monday", at: monday },
      ];
}

/** What "Remind me" offers: in 20 minutes, in an hour, tomorrow at 9:00, and next week. */
export function reminderPresets(now: Date): readonly Preset[] {
  return [
    { id: "in20", at: new Date(now.getTime() + 20 * 60_000) },
    { id: "in60", at: new Date(now.getTime() + 60 * 60_000) },
    { id: "tomorrow", at: dayAt(now, 1, 9) },
    { id: "nextWeek", at: nextMonday(now) },
  ];
}

/** Which day `at` is, as words choose: `today`, `tomorrow`, `yesterday`, or `other`. */
export type DayName = "today" | "tomorrow" | "yesterday" | "other";

/** The number of local days from `now`'s day to `at`'s. */
export function daysFrom(now: Date, at: Date): number {
  const start = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  return Math.round((start(at) - start(now)) / 86_400_000);
}

export function dayName(now: Date, at: Date): DayName {
  switch (daysFrom(now, at)) {
    case 0:
      return "today";
    case 1:
      return "tomorrow";
    case -1:
      return "yesterday";
    default:
      return "other";
  }
}

/** The local day of `at`, as a key: messages are grouped by it. */
export function dayKey(at: Date): string {
  return `${at.getFullYear()}-${at.getMonth() + 1}-${at.getDate()}`;
}

/** At most a year ahead, as Chat allows (decision 0056); not in the past. */
export function withinAYear(now: Date, at: Date): boolean {
  return at.getTime() > now.getTime() && at.getTime() <= now.getTime() + 366 * 86_400_000;
}
