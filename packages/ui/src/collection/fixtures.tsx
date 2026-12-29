/** Sample data for the collection stories: a mailbox, folders and bugs. The data is invented. */

import type { GlyphColor } from "@scribant/tokens";

export interface Message {
  readonly id: string;
  readonly from: string;
  readonly color: GlyphColor;
  readonly subject: string;
  readonly time: string;
  readonly unread: boolean;
}

export const messages: readonly Message[] = [
  { id: "m1", from: "Priya Raman", color: "violet", subject: "Mockups for the Appearance sheet", time: "09:14", unread: true },
  { id: "m2", from: "Jonas Weber", color: "teal", subject: "Deploy window moved to Thursday", time: "08:52", unread: true },
  { id: "m3", from: "Lena Fischer", color: "green", subject: "Re: Postgres upgrade plan", time: "Yesterday", unread: false },
  { id: "m4", from: "Jamal Okafor", color: "orange", subject: "Customer escalation: export timeouts", time: "Yesterday", unread: false },
  { id: "m5", from: "Sam Ortiz", color: "blue", subject: "Quarterly planning notes", time: "Mon", unread: false },
];

/** `count` messages, for the virtualized stories. */
export function manyMessages(count: number): Message[] {
  return Array.from({ length: count }, (_, index) => {
    const base = messages[index % messages.length] ?? messages[0];
    if (base === undefined) {
      throw new Error("no sample messages");
    }
    return { ...base, id: `n${index + 1}`, subject: `Message ${index + 1}`, unread: index % 7 === 0 };
  });
}

export interface Bug {
  readonly id: number;
  readonly title: string;
  readonly severity: "Critical" | "High" | "Medium" | "Low";
  readonly assignee: string;
  readonly age: number;
}

export const bugs: readonly Bug[] = [
  { id: 412, title: "Export times out for large spaces", severity: "Critical", assignee: "Jonas Weber", age: 2 },
  { id: 398, title: "Mention picker misses new members", severity: "High", assignee: "Priya Raman", age: 6 },
  { id: 405, title: "Thread pane loses scroll position", severity: "Medium", assignee: "Lena Fischer", age: 4 },
  { id: 377, title: "Night shift chip colour too faint", severity: "Low", assignee: "Sam Ortiz", age: 13 },
  { id: 409, title: "Calendar invite shows wrong zone", severity: "High", assignee: "Jamal Okafor", age: 3 },
];

export function manyBugs(count: number): Bug[] {
  const severities: Bug["severity"][] = ["Critical", "High", "Medium", "Low"];
  return Array.from({ length: count }, (_, index) => ({
    id: 1000 + index,
    title: `Bug ${index + 1}`,
    severity: severities[index % severities.length] ?? "Low",
    assignee: bugs[index % bugs.length]?.assignee ?? "Sam Ortiz",
    age: index % 30,
  }));
}
