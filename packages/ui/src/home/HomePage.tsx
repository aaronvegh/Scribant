/**
 * Home (spec 8.6, decision 0078), as in `focus-home.png`: a greeting for the time of day, up to
 * three "Needs you" cards that each say why they are there, then the lists: unread
 * conversations, mail waiting on the user, the support tickets and issues assigned to them, mail
 * waiting on others, the documents they opened lately, and what they starred. Each item opens
 * where it is shown. With more than one org on the Mac, a switch shows every org together, each
 * item carrying its org's colour and name.
 *
 * Lists with nothing in them are left out, as are apps that do not exist yet.
 */

import type { ReactNode } from "react";
import { Heading } from "react-aria-components";

import { AppGlyph } from "../glyph/AppGlyph.tsx";
import { Button } from "../button/Button.tsx";
import { List, ListItem } from "../list/List.tsx";
import { useStrings, type Translate } from "../l10n/Strings.tsx";
import { useMailWords, type MailWords } from "../mail/words.ts";
import type { ShellApp } from "../shell/types.ts";
import { severityWords, statusWords as issueStatusWords } from "../issues/Issues.tsx";
import { priorityWords, statusWords } from "../support/Ticket.tsx";
import { Switch } from "../switch/Switch.tsx";
import { cssVar, glyphToken } from "@scribant/tokens";
import type { HomeAppId, HomeData, HomeItem } from "./types.ts";

import "./home.css";

export interface HomePageProps {
  /** The person's name, as the directory gives it; empty until it arrives. */
  readonly name: string;
  readonly now: Date;
  /** Home's lists; `null` while they load. */
  readonly data: HomeData | null;
  /** How each app is shown: its name, icon and colour. */
  readonly apps: Readonly<Record<HomeAppId, ShellApp>>;
  readonly onOpen: (item: HomeItem) => void;
  /** Whether every org shows together, and changing it; absent with one org. */
  readonly everyOrg?: { readonly on: boolean; readonly onChange: (on: boolean) => void };
  /** On the iPhone, whose bar has no room for it: the person's picture, with their orgs and Settings
   * under it, at the top of Home (decision 0120). */
  readonly account?: ReactNode;
}

/** The greeting's part of the day: morning until noon, afternoon until six, then evening. */
export function partOfDay(now: Date): "morning" | "afternoon" | "evening" {
  const hour = now.getHours();
  return hour < 12 ? "morning" : hour < 18 ? "afternoon" : "evening";
}

/** The name the greeting uses: the first of the person's names. */
export function greetingName(name: string): string {
  return name.trim().split(/\s+/u)[0] ?? "";
}

/** What an item says under its name: why it is here. In Your tickets, a ticket's number, status and priority. */
function detailOf(item: HomeItem, words: MailWords, t: Translate, list?: (typeof LISTS)[number]): string | undefined {
  let detail: string | undefined;
  if (item.app === "issues") {
    detail = item.severity === null
      ? t("home-issue", { issue: item.issueKey, status: issueStatusWords(t, item.status), list: item.list })
      : t("home-issue-severity", { issue: item.issueKey, status: issueStatusWords(t, item.status), severity: severityWords(t, item.severity), list: item.list });
  } else if (item.app === "docs") {
    detail = item.where === "" ? undefined : item.where;
  } else if (list === "tickets" && item.app === "mail" && item.ticket !== null) {
    detail = t("home-ticket", { ticket: t("ticket-number", { prefix: item.ticket.prefix, number: String(item.ticket.number) }), status: statusWords(t, item.ticket.status), priority: priorityWords(t, item.ticket.priority), from: item.from });
  } else if (item.app === "chat") {
    if (item.mentions > 0) detail = t("home-mentions", { count: item.mentions });
    else if (item.unread > 0) detail = t("home-new-messages", { count: item.unread });
  } else {
    // A date the core gives that is not one is left unsaid, not shown as "Invalid Date".
    const by = (at: string | null): string | null => {
      const date = at === null ? null : new Date(at);
      return date === null || Number.isNaN(date.getTime()) ? null : words.date(date);
    };
    const onMe = by(item.waitingOnMe);
    const onOthers = by(item.waitingOnOthers);
    if (item.awaitingDecision) {
      detail = onMe === null ? t("home-approve", { from: item.from }) : t("home-approve-by", { from: item.from, date: onMe });
    } else if (item.waitingOnMe !== null) {
      detail = onMe === null ? t("home-reply", { from: item.from }) : t("home-reply-by", { from: item.from, date: onMe });
    } else if (item.waitingOnOthers !== null) {
      detail = onOthers === null ? t("home-others") : t("home-others-by", { date: onOthers });
    } else {
      detail = t("home-from", { from: item.from });
    }
  }
  if (item.org === null) return detail;
  return detail === undefined ? item.org.name : t("home-in-org", { org: item.org.name, detail });
}

/** When an item's newest message came, if the core gave a time. */
function timeOf(item: HomeItem): Date | null {
  const at = item.at === null ? null : new Date(item.at);
  return at === null || Number.isNaN(at.getTime()) ? null : at;
}

function titleOf(item: HomeItem, t: Translate): string {
  if (item.app === "mail") return item.subject === "" ? t("mail-no-subject") : item.subject;
  return item.title;
}

function emphasized(item: HomeItem): boolean {
  if (item.app === "chat") return item.mentions > 0 || (item.direct && item.unread > 0);
  return item.app === "mail" ? item.unread : false;
}

/** An item's glyph, after its org's colour when every org shows. */
function Leading({ item, apps, size = "small" }: { readonly item: HomeItem; readonly apps: HomePageProps["apps"]; readonly size?: "small" | "medium" }): ReactNode {
  const app = apps[item.app];
  return (
    <span className="cl-home-leading">
      {item.org !== null && <span className="cl-home-swatch" style={{ background: cssVar[glyphToken(item.org.color)] }} />}
      <AppGlyph icon={app.icon} color={app.color} size={size} />
    </span>
  );
}

/** The lists, in the order the spec gives them. */
const LISTS = ["unread", "waitingOnMe", "tickets", "issues", "waitingOnOthers", "documents", "starred"] as const;

function headingOf(list: (typeof LISTS)[number], t: Translate): string {
  switch (list) {
    case "unread":
      return t("home-unread");
    case "waitingOnMe":
      return t("home-waiting-on-me");
    case "tickets":
      return t("home-tickets");
    case "issues":
      return t("home-issues");
    case "documents":
      return t("home-documents");
    case "waitingOnOthers":
      return t("home-waiting-on-others");
    case "starred":
      return t("home-starred");
  }
}

export function HomePage({ name, now, data, apps, onOpen, everyOrg, account }: HomePageProps): ReactNode {
  const t = useStrings();
  const words = useMailWords(now);
  const first = greetingName(name);
  const part = partOfDay(now);
  const greeting =
    first === ""
      ? t(part === "morning" ? "home-morning" : part === "afternoon" ? "home-afternoon" : "home-evening")
      : t(part === "morning" ? "home-morning-name" : part === "afternoon" ? "home-afternoon-name" : "home-evening-name", { name: first });
  const lists = data === null ? [] : LISTS.filter((list) => data[list].length > 0);
  return (
    <div className="cl-home">
      <div className="cl-home-page">
        <header className="cl-home-head" data-account={account !== undefined || undefined}>
          <div className="cl-home-greeting">
            <h1 className="cl-home-title">{greeting}</h1>
            <p className="cl-home-summary">
              {data === null ? t("home-loading") : lists.length === 0 ? t("home-caught-up") : t("home-summary", { count: data.needsYou.length })}
            </p>
          </div>
          {account !== undefined && <div className="cl-home-account">{account}</div>}
          {everyOrg !== undefined && (
            <Switch isSelected={everyOrg.on} onChange={everyOrg.onChange}>
              {t("home-every-org")}
            </Switch>
          )}
        </header>
        {data !== null && data.needsYou.length > 0 && (
          <section className="cl-home-section" aria-labelledby="cl-home-needs">
            <Heading level={2} id="cl-home-needs" className="cl-home-heading">
              {t("home-needs-you")}
            </Heading>
            <ul className="cl-home-cards">
              {data.needsYou.map((item) => {
                const app = apps[item.app];
                return (
                  <li key={item.key} className="cl-home-card">
                    <Leading item={item} apps={apps} size="medium" />
                    <h3 className="cl-home-card-title">{titleOf(item, t)}</h3>
                    <p className="cl-home-card-detail">{detailOf(item, words, t)}</p>
                    <span className="cl-home-card-action">
                      <Button variant="primary" onPress={() => onOpen(item)} aria-label={t("home-open-item", { app: app.name, item: titleOf(item, t) })}>
                        {t("home-open", { app: app.name })}
                      </Button>
                    </span>
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        {lists.length > 0 && (
          <div className="cl-home-lists">
            {lists.map((list) => (
              <section key={list} className="cl-home-section" aria-labelledby={`cl-home-${list}`}>
                <Heading level={2} id={`cl-home-${list}`} className="cl-home-heading">
                  {headingOf(list, t)}
                </Heading>
                <List aria-labelledby={`cl-home-${list}`} items={data?.[list] ?? []} onAction={(key) => {
                  const item = data?.[list].find((i) => i.key === key);
                  if (item !== undefined) onOpen(item);
                }}>
                  {(item) => {
                    const detail = detailOf(item, words, t, list);
                    const at = timeOf(item);
                    return (
                      <ListItem
                        id={item.key}
                        title={titleOf(item, t)}
                        emphasized={emphasized(item)}
                        leading={<Leading item={item} apps={apps} />}
                        {...(detail === undefined ? {} : { description: detail })}
                        {...(at === null ? {} : { trailing: words.short(at) })}
                      />
                    );
                  }}
                </List>
              </section>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
