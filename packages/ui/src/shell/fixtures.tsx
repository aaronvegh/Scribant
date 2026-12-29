/**
 * Apps for the shell's stories, with invented content in the spirit of the mockups. Stories
 * only: the real apps arrive with their phases.
 */

import { FileText, House, Kanban, LayoutGrid, Mail, MessageCircle, Siren, UsersRound, Video } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { useColumn } from "./Column.tsx";
import type { AppView } from "./Shell.tsx";
import type { OrgSwitcherProps } from "./OrgSwitcher.tsx";
import type { ShellApp } from "./types.ts";

import "./fixtures.css";

export const sampleApps: readonly ShellApp[] = [
  { id: "home", name: "Home", icon: House, color: "slate" },
  { id: "chat", name: "Chat", icon: MessageCircle, color: "teal" },
  { id: "mail", name: "Mail", icon: Mail, color: "blue" },
  { id: "docs", name: "Docs", icon: FileText, color: "violet" },
  { id: "projects", name: "Projects", icon: Kanban, color: "orange" },
  { id: "bugs", name: "Bug triage", icon: LayoutGrid, color: "pink" },
  { id: "calls", name: "Calls", icon: Video, color: "green" },
  { id: "hiring", name: "Hiring", icon: UsersRound, color: "amber" },
  { id: "incidents", name: "Incidents", icon: Siren, color: "orange" },
];

export const samplePinned = ["home", "chat", "mail", "docs", "projects", "calls"];

/** Sam, in three orgs, with Northwind Labs current. The handlers are the story's to give. */
export const sampleSwitcher: Pick<OrgSwitcherProps, "person" | "orgs" | "current"> = {
  person: "Sam Ortiz",
  current: "northwind",
  orgs: [
    { id: "northwind", name: "Northwind Labs", color: "blue", status: "Up to date" },
    { id: "fjordsoft", name: "Fjordsoft", color: "teal", status: "2 waiting to send" },
    { id: "kestrel", name: "Kestrel Works", color: "amber", status: "Offline, trying again in 30 s" },
  ],
};

const places: Readonly<Record<string, { title: string; list: readonly string[]; body: readonly string[] }>> = {
  home: {
    title: "Good morning, Sam",
    list: [],
    body: ["Three things need you today.", "Review PR #418 and close BUG-142.", "Approve the Q4 hosting budget."],
  },
  chat: {
    title: "#platform-dev",
    list: ["#platform-dev", "#release-0-3", "#sync-engine", "#support", "Jonas Weber"],
    body: ["Jonas Weber: Pushed the fix for the cursor gap.", "Maya Chen: Plan updated: freeze moves to Monday if this lands."],
  },
  mail: {
    title: "Inbox",
    list: ["Inbox", "Sent", "Drafts", "Support"],
    body: ["Priya Nair: Q4 hosting budget", "Northwind: Proposal follow-up"],
  },
  docs: {
    title: "Release 0.3 plan",
    list: ["Design notes", "Runbooks", "Release 0.3 plan", "Release 0.2 retro"],
    body: ["Ship reliable sync for teams that close their laptops.", "Before we cut: merge PR #418, close BUG-142."],
  },
  projects: {
    title: "Release 0.3",
    list: ["Release 0.3", "Website", "Hiring"],
    body: ["In review: Pricing page copy.", "In progress: Sync stall after wake."],
  },
  bugs: {
    title: "BUG-142",
    list: ["Open", "Mine", "Release 0.3"],
    body: ["Sync stalls after the Mac wakes from sleep.", "Assignee: Jonas Weber."],
  },
  calls: {
    title: "Design review",
    list: ["Design review", "Standup", "Northwind prep"],
    body: ["Priya is presenting.", "Agenda is in the plan."],
  },
};

/** What a sample app shows: its title, its places and the lines of what is open. */
export function samplePlace(app: string): { readonly title: string; readonly list: readonly string[]; readonly body: readonly string[] } | undefined {
  return places[app];
}

/** A list an app shows as a pane in a wide column, or in the title's panel in a narrow one. */
function Navigation({ items }: { readonly items: readonly string[] }): ReactNode {
  const { closeNavigator } = useColumn();
  return (
    <ul className="story-app-nav">
      {items.map((item) => (
        <li key={item}>
          <Button variant="quiet" onPress={closeNavigator}>
            {item}
          </Button>
        </li>
      ))}
    </ul>
  );
}

function Content({ list, body }: { readonly list: readonly string[]; readonly body: readonly string[] }): ReactNode {
  const { narrow } = useColumn();
  return (
    <div className="story-app" data-narrow={narrow || undefined}>
      {!narrow && list.length > 0 && (
        <nav className="story-app-pane" aria-label="Navigation">
          <Navigation items={list} />
        </nav>
      )}
      <div className="story-app-main">
        {body.map((line) => (
          <p key={line}>{line}</p>
        ))}
      </div>
    </div>
  );
}

export function renderSampleApp(app: ShellApp): AppView {
  const place = places[app.id] ?? { title: app.name, list: [], body: [] };
  return {
    title: place.title,
    ...(place.list.length > 0 ? { navigator: <Navigation items={place.list} /> } : {}),
    content: <Content list={place.list} body={place.body} />,
  };
}
