/**
 * Home's lists as the page shows them (decision 0078), from each org's `home` live query: named
 * with that org's directory, and, when every org shows, put together by the same rules each
 * org's lists follow.
 */

import type { ConversationEntry, DocsPathEntry, HomeDocument, HomeIssue, HomeMail, HomeOverview } from "@scribant/bridge";
import type { HomeData, HomeItem, HomeOrg, IssueStatus, Person, Severity, TicketPriority, TicketStatus } from "@scribant/ui";

/** One org's Home, with what names its people. */
export interface HomeSource {
  readonly account: string;
  /** Set when every org shows, so each item carries it. */
  readonly org: HomeOrg | null;
  readonly overview: HomeOverview;
  readonly person: (who: string) => Person;
  /** A conversation's title: "#platform-dev", or the people in it. */
  readonly title: (conversation: ConversationEntry) => string;
  /** A container's name in a document's path: My files and Templates have none of their own. */
  readonly container: (entry: DocsPathEntry) => string;
}

/** Where an item opens: its account, and the object that app opens. */
export interface Opening {
  readonly account: string;
  readonly object: string;
}

export interface HomeShown {
  readonly data: HomeData;
  readonly openings: ReadonlyMap<string, Opening>;
}

/** A time, for ordering; one that is not a time is `null`. */
function time(at: string | null): number | null {
  if (at === null) return null;
  const ms = Date.parse(at);
  return Number.isNaN(ms) ? null : ms;
}

/** Newest first; those with no time last. */
function newest(a: HomeItem, b: HomeItem): number {
  return (time(b.at) ?? -Infinity) - (time(a.at) ?? -Infinity);
}

/** Soonest due first, those due by no time after them, ties newest first. */
function soonest(due: (item: HomeItem) => string | null) {
  return (a: HomeItem, b: HomeItem): number => {
    const [x, y] = [time(due(a)), time(due(b))];
    if (x !== null && y !== null && x !== y) return x - y;
    if (x !== null && y === null) return -1;
    if (x === null && y !== null) return 1;
    return newest(a, b);
  };
}

const onMe = (item: HomeItem): string | null => (item.app === "mail" ? item.waitingOnMe : null);
const onOthers = (item: HomeItem): string | null => (item.app === "mail" ? item.waitingOnOthers : null);

/** Why an item is in "Needs you", in the order the rules take them. */
function rank(item: HomeItem): number {
  if (item.app !== "mail") return 2;
  return item.awaitingDecision ? 0 : 1;
}

/** "Needs you" across orgs: approvals, then replies soonest due, then unread newest. */
function needsOrder(a: HomeItem, b: HomeItem): number {
  return rank(a) - rank(b) || (a.app === "mail" ? soonest(onMe)(a, b) : newest(a, b));
}

/** How urgent a ticket is: urgent first. */
const URGENCY: readonly TicketPriority[] = ["urgent", "high", "normal", "low"];
const STATUSES: readonly TicketStatus[] = ["new", "open", "waiting", "solved"];

/** A status as the core gives it; one not known reads as open. */
const statusOf = (status: string): TicketStatus => STATUSES.find((s) => s === status) ?? "open";
/** A priority as the core gives it; one not known reads as normal. */
const priorityOf = (priority: string): TicketPriority => URGENCY.find((p) => p === priority) ?? "normal";

const ISSUE_STATUSES: readonly IssueStatus[] = ["triage", "open", "progress", "fixed", "wontfix"];
const SEVERITIES: readonly Severity[] = ["critical", "high", "medium", "low"];
/** An issue's status as the core gives it; one not known reads as open. */
const issueStatusOf = (status: string): IssueStatus => ISSUE_STATUSES.find((s) => s === status) ?? "open";
/** A severity as the core gives it; one not known is none. */
const severityOf = (severity: string | null): Severity | null => SEVERITIES.find((s) => s === severity) ?? null;

/** Your issues across orgs, as each org's are: the most severe first, none last, then the most lately changed. */
function issueOrder(a: HomeItem, b: HomeItem): number {
  const rank = (i: HomeItem): number => {
    const at = i.app === "issues" && i.severity !== null ? SEVERITIES.indexOf(i.severity) : -1;
    return at === -1 ? SEVERITIES.length : at;
  };
  return rank(a) - rank(b) || newest(a, b);
}

/** Your tickets across orgs, as each org's are: the most urgent first, waiting on the customer last, then newest. */
function ticketOrder(a: HomeItem, b: HomeItem): number {
  const ta = a.app === "mail" ? a.ticket : null;
  const tb = b.app === "mail" ? b.ticket : null;
  if (ta === null || tb === null) return newest(a, b);
  const urgency = URGENCY.indexOf(ta.priority) - URGENCY.indexOf(tb.priority);
  const waiting = Number(ta.status === "waiting") - Number(tb.status === "waiting");
  return urgency || waiting || newest(a, b);
}

/** At most this many cards in "Needs you", across every org as in one. */
export const NEEDS_YOU_MOST = 3;

/** At most this many recent documents, across every org as in one. */
export const DOCUMENTS_MOST = 5;

/** Home's lists from each org's, named, and put together when there are several. */
export function homeShown(sources: readonly HomeSource[]): HomeShown {
  const openings = new Map<string, Opening>();
  const lists = {
    needsYou: [] as HomeItem[],
    unread: [] as HomeItem[],
    waitingOnMe: [] as HomeItem[],
    tickets: [] as HomeItem[],
    issues: [] as HomeItem[],
    waitingOnOthers: [] as HomeItem[],
    documents: [] as HomeItem[],
    starred: [] as HomeItem[],
  };
  for (const { account, org, overview, person, title, container } of sources) {
    const issue = ({ issue: i, listName }: HomeIssue): HomeItem => {
      const key = `${account}\nissues\n${i.id}`;
      openings.set(key, { account, object: i.id });
      return { app: "issues", key, org, at: i.modifiedAt, title: i.title, issueKey: i.key, status: issueStatusOf(i.status), severity: severityOf(i.severity), list: listName };
    };
    const document = ({ item, path }: HomeDocument): HomeItem => {
      const key = `${account}\ndocs\n${item.id}`;
      openings.set(key, { account, object: item.id });
      return { app: "docs", key, org, at: item.modified, title: item.name, kind: item.kind === "file" ? "file" : "document", where: path.map(container).join(" › ") };
    };
    const chat = (c: ConversationEntry): HomeItem => {
      const key = `${account}\nchat\n${c.id}`;
      openings.set(key, { account, object: c.id });
      return { app: "chat", key, org, at: c.lastMessageAt, title: title(c), direct: c.kind === "direct", unread: c.unread, mentions: c.mentions };
    };
    const mail = (m: HomeMail): HomeItem => {
      const key = `${account}\nmail\n${m.conversation}`;
      openings.set(key, { account, object: m.item });
      return {
        app: "mail",
        key,
        org,
        at: m.at,
        subject: m.subject,
        from: person(m.from).name,
        unread: m.unread,
        waitingOnMe: m.waitingOnMe,
        waitingOnOthers: m.waitingOnOthers,
        awaitingDecision: m.awaitingDecision,
        ticket: m.ticket === null ? null : { prefix: m.ticket.key, number: m.ticket.number, status: statusOf(m.ticket.status), priority: priorityOf(m.ticket.priority) },
      };
    };
    lists.needsYou.push(...overview.needsYou.map((n) => (n.reason === "unread" ? chat(n.conversation) : mail(n.mail))));
    lists.unread.push(...overview.unread.map(chat));
    lists.waitingOnMe.push(...overview.waitingOnMe.map(mail));
    lists.tickets.push(...overview.tickets.map(mail));
    lists.issues.push(...overview.issues.map(issue));
    lists.waitingOnOthers.push(...overview.waitingOnOthers.map(mail));
    lists.documents.push(...overview.documents.map(document));
    lists.starred.push(...overview.starred.map((s) => (s.kind === "conversation" ? chat(s.conversation) : mail(s.mail))));
  }
  // One org's lists are in order already; several are put in the same order together.
  if (sources.length > 1) {
    lists.needsYou.sort(needsOrder);
    lists.unread.sort(newest);
    lists.waitingOnMe.sort(soonest(onMe));
    lists.tickets.sort(ticketOrder);
    lists.issues.sort(issueOrder);
    lists.waitingOnOthers.sort(soonest(onOthers));
    lists.documents.sort(newest);
    lists.documents.splice(DOCUMENTS_MOST);
    lists.starred.sort(newest);
  }
  return { data: { ...lists, needsYou: lists.needsYou.slice(0, NEEDS_YOU_MOST) }, openings };
}
