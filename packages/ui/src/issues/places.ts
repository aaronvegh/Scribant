/**
 * What Issues' places mean (decision 0104): which issues each view, milestone and component
 * shows, as the core's filter, and how an issue's history reads. Free of React, so that it is
 * tested on its own.
 */

import type { IssueChange, IssueFilterChoice, IssuePlace, IssueStatus, IssueView } from "./types.ts";

/** The filter the core's `issueList` query takes. */
export interface CoreIssueFilter {
  statuses?: string[];
  assignee?: string;
  severity?: string;
  component?: string;
  milestone?: string;
  text?: string;
}

const NOT_DONE: readonly IssueStatus[] = ["triage", "open", "progress"];

/** The issues a place shows, narrowed by the filters chosen under it. */
export function filterFor(place: IssuePlace, choice: IssueFilterChoice): CoreIssueFilter {
  const filter: CoreIssueFilter = {};
  switch (place.kind) {
    case "view":
      switch (place.view) {
        case "triage":
          filter.statuses = ["triage"];
          break;
        case "open":
          filter.statuses = ["open", "progress"];
          break;
        case "mine":
          filter.statuses = [...NOT_DONE];
          filter.assignee = "me";
          break;
        case "unassigned":
          filter.statuses = [...NOT_DONE];
          filter.assignee = "none";
          break;
        case "closed":
          filter.statuses = ["fixed", "wontfix"];
          break;
      }
      break;
    case "milestone":
      // A milestone shows all its issues, done ones too: its board has a Fixed column.
      filter.milestone = place.id;
      break;
    case "component":
      filter.statuses = [...NOT_DONE];
      filter.component = place.name;
      break;
  }
  if (choice.severity !== null) filter.severity = choice.severity;
  if (choice.component !== null && place.kind !== "component") filter.component = choice.component;
  if (choice.milestone !== null && place.kind !== "milestone") filter.milestone = choice.milestone;
  const text = choice.text.trim();
  if (text !== "") filter.text = text;
  return filter;
}

/** A place as a key, for selection and for remembering it. */
export function placeKey(place: IssuePlace): string {
  switch (place.kind) {
    case "view":
      return `view:${place.view}`;
    case "milestone":
      return `milestone:${place.id}`;
    case "component":
      return `component:${place.name}`;
  }
}

const VIEWS: readonly IssueView[] = ["triage", "open", "mine", "unassigned", "closed"];

/** The place a key names, if it is one. */
export function placeOf(key: string): IssuePlace | null {
  const at = key.indexOf(":");
  if (at < 0) return null;
  const kind = key.slice(0, at);
  const rest = key.slice(at + 1);
  if (kind === "view") {
    const view = VIEWS.find((v) => v === rest);
    return view === undefined ? null : { kind: "view", view };
  }
  if (kind === "milestone" && rest !== "") return { kind: "milestone", id: rest };
  if (kind === "component" && rest !== "") return { kind: "component", name: rest };
  return null;
}

/** The statuses a board shows as columns: open, in progress and fixed, with triage and won't fix only when it has them. */
export function boardColumns(statuses: readonly string[]): readonly IssueStatus[] {
  const has = (s: IssueStatus): boolean => statuses.includes(s);
  return [...(has("triage") ? (["triage"] as const) : []), "open", "progress", "fixed", ...(has("wontfix") ? (["wontfix"] as const) : [])];
}

/** Something that happened to an issue, as its history says it. */
export type IssueEvent =
  | { readonly kind: "filed"; readonly at: string; readonly by: string }
  | { readonly kind: "status"; readonly at: string; readonly by: string; readonly status: string }
  | { readonly kind: "assigned"; readonly at: string; readonly by: string; readonly to: string | null }
  | { readonly kind: "severity"; readonly at: string; readonly by: string; readonly severity: string | null }
  | { readonly kind: "component"; readonly at: string; readonly by: string; readonly component: string | null }
  | { readonly kind: "milestone"; readonly at: string; readonly by: string; readonly milestone: string | null }
  | { readonly kind: "title"; readonly at: string; readonly by: string; readonly title: string }
  | { readonly kind: "description"; readonly at: string; readonly by: string };

function newValue(changes: unknown, field: string): { readonly changed: boolean; readonly value: unknown } {
  if (typeof changes !== "object" || changes === null) return { changed: false, value: null };
  const entry = (changes as Record<string, unknown>)[field];
  if (typeof entry !== "object" || entry === null || !("new" in entry)) return { changed: false, value: null };
  return { changed: true, value: (entry as { new: unknown }).new };
}

function text(value: unknown): string | null {
  return typeof value === "string" && value !== "" ? value : null;
}

/** An issue's history as events, oldest first: what each change did, field by field. */
export function historyEvents(changes: readonly IssueChange[]): readonly IssueEvent[] {
  const events: IssueEvent[] = [];
  for (const c of changes) {
    const { at, by } = c;
    if (c.change === "create") {
      events.push({ kind: "filed", at, by });
      continue;
    }
    if (c.change === "transition") {
      const to = newValue(c.changes, "lifecycle_state");
      const status = text(to.value);
      if (status !== null) events.push({ kind: "status", at, by, status });
      continue;
    }
    if (c.change !== "update") continue;
    const field = (name: string): { readonly changed: boolean; readonly value: unknown } => newValue(c.changes, name);
    const assignee = field("assignee");
    if (assignee.changed) events.push({ kind: "assigned", at, by, to: text(assignee.value) });
    const severity = field("severity");
    if (severity.changed) events.push({ kind: "severity", at, by, severity: text(severity.value) });
    const component = field("component");
    if (component.changed) events.push({ kind: "component", at, by, component: text(component.value) });
    const milestone = field("milestone");
    if (milestone.changed) events.push({ kind: "milestone", at, by, milestone: text(milestone.value) });
    const title = field("title");
    const titled = text(title.value);
    if (title.changed && titled !== null) events.push({ kind: "title", at, by, title: titled });
    if (field("description").changed) events.push({ kind: "description", at, by });
  }
  return events;
}

/** A key from a name: its words' first letters, or its first letters, in capitals. */
export function keyFrom(name: string): string {
  const words = name
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toUpperCase()
    .split(/[^A-Z0-9]+/u)
    .filter((w) => w !== "");
  const initials = words.length > 1 ? words.map((w) => w[0] ?? "").join("") : (words[0] ?? "").slice(0, 4);
  const key = initials.replace(/^[0-9]+/u, "").slice(0, 10);
  return key.length >= 2 ? key : (words.join("").replace(/^[0-9]+/u, "").slice(0, 4) || "");
}
