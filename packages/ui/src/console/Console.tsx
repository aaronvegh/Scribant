/**
 * The admin console's frame (spec 10.1, the Phase 4 plan's step 10): an app of its own in the
 * bar, shown only to Owners, Admins and Auditors. Its areas down the side, what an area lists in
 * the middle, and what is chosen on the right, as Issues lays out its three. An area with nothing
 * to list, Policies or Health, is one page beside the areas. On the iPhone the three are screens,
 * each over the one before (decision 0120).
 */

import { Activity, AtSign, FolderTree, type LucideIcon, Rocket, MonitorSmartphone, ScrollText, ShieldAlert, SlidersHorizontal, Users } from "lucide-react";
import type { ReactNode } from "react";
import { Header, ListBox, ListBoxItem, ListBoxSection } from "react-aria-components";

import { useColumn, useStacked } from "../shell/Column.tsx";
import { PaneStack, type PhonePanes } from "../shell/Stack.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { AREAS, type ConsoleArea, type ConsoleRole } from "./types.ts";

import "../chat/conversation-nav.css";
import "./console.css";

type Strings = ReturnType<typeof useStrings>;

const ICONS: Record<ConsoleArea, LucideIcon> = {
  start: Rocket,
  people: Users,
  devices: MonitorSmartphone,
  spaces: FolderTree,
  policies: SlidersHorizontal,
  "mail-domains": AtSign,
  audit: ScrollText,
  emergency: ShieldAlert,
  health: Activity,
};

/** An area's name, as the navigation and the bar give it. */
export function areaName(t: Strings, area: ConsoleArea): string {
  switch (area) {
    case "start":
      return t("console-area-start");
    case "people":
      return t("console-area-people");
    case "devices":
      return t("console-area-devices");
    case "spaces":
      return t("console-area-spaces");
    case "policies":
      return t("console-area-policies");
    case "mail-domains":
      return t("console-area-mail-domains");
    case "audit":
      return t("console-area-audit");
    case "emergency":
      return t("console-area-emergency");
    case "health":
      return t("console-area-health");
  }
}

function roleName(t: Strings, role: ConsoleRole): string {
  switch (role) {
    case "owner":
      return t("console-you-owner");
    case "admin":
      return t("console-you-admin");
    case "auditor":
      return t("console-you-auditor");
  }
}

/** The org's areas, and those that watch over it. */
const ORG: readonly ConsoleArea[] = ["start", "people", "devices", "spaces", "policies", "mail-domains"];

export interface ConsoleNavProps {
  readonly org: string;
  readonly role: ConsoleRole;
  /** The areas this role may open. */
  readonly areas: readonly ConsoleArea[];
  readonly area: ConsoleArea;
  readonly onSelect: (area: ConsoleArea) => void;
  /** What waits for someone in each area: devices to approve, requests, a failing check. */
  readonly waiting: Partial<Record<ConsoleArea, number>>;
}

/** The console's areas, with what waits in each. */
export function ConsoleNav({ org, role, areas, area, onSelect, waiting }: ConsoleNavProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  const row = (a: ConsoleArea): ReactNode => {
    const Icon = ICONS[a];
    const count = waiting[a] ?? 0;
    const name = areaName(t, a);
    return (
      <ListBoxItem key={a} id={a} textValue={name} className="cl-nav-row" data-unread={count > 0 || undefined}>
        <Icon className="cl-nav-icon" aria-hidden="true" focusable="false" />
        <span className="cl-nav-name">{name}</span>
        {count > 0 && (
          <span className="cl-nav-count" data-mentions aria-label={t("console-waiting", { count })}>
            {count}
          </span>
        )}
      </ListBoxItem>
    );
  };
  const section = (id: string, heading: string, list: readonly ConsoleArea[]): ReactNode =>
    list.length === 0 ? null : (
      <ListBoxSection id={id} className="cl-nav-section">
        <Header className="cl-nav-heading">{heading}</Header>
        {list.map(row)}
      </ListBoxSection>
    );
  return (
    <nav className="cl-nav cl-console-nav" aria-label={t("console-nav")}>
      <div className="cl-console-nav-top">
        <span className="cl-console-nav-org">{org}</span>
        <span className="cl-console-nav-role">{roleName(t, role)}</span>
      </div>
      <ListBox
        className="cl-nav-list"
        aria-label={t("console-nav")}
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={stacked ? [] : [area]}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          const found = AREAS.find((a) => a === key);
          if (found !== undefined) onSelect(found);
        }}
      >
        {section("org", t("console-nav-org"), areas.filter((a) => ORG.includes(a)))}
        {section("oversight", t("console-nav-oversight"), areas.filter((a) => !ORG.includes(a)))}
      </ListBox>
    </nav>
  );
}

export interface ConsoleLayoutProps {
  readonly nav: ReactNode;
  /** What the area lists; an area with nothing to list leaves it out, and its page takes the rest. */
  readonly list?: ReactNode;
  /** What is chosen from the list, or the area's page. */
  readonly detail: ReactNode;
  /** Whether something is chosen: in a narrow column it then takes the list's place. */
  readonly reading: boolean;
  readonly phone?: PhonePanes;
}

/** The areas, the list and what is chosen, as the column's width allows. */
export function ConsoleLayout({ nav, list, detail, reading, phone }: ConsoleLayoutProps): ReactNode {
  const { narrow, pair, phone: onPhone } = useColumn();
  if (onPhone && phone !== undefined) {
    return list === undefined ? <PaneStack nav={nav} list={detail} detail={null} reading={false} phone={phone} /> : <PaneStack nav={nav} list={list} detail={detail} reading={reading} phone={phone} />;
  }
  if (list === undefined) {
    return (
      <div className="cl-console" data-panes={narrow ? "one" : "page"}>
        {!narrow && <div className="cl-console-nav-pane">{nav}</div>}
        <div className="cl-console-detail">{detail}</div>
      </div>
    );
  }
  if (pair || narrow) {
    return (
      <div className="cl-console" data-panes={pair ? "pair" : "one"}>
        {(pair || !reading) && <div className="cl-console-list">{list}</div>}
        {(pair || reading) && <div className="cl-console-detail">{detail}</div>}
      </div>
    );
  }
  return (
    <div className="cl-console">
      <div className="cl-console-nav-pane">{nav}</div>
      <div className="cl-console-list">{list}</div>
      <div className="cl-console-detail">{detail}</div>
    </div>
  );
}

export interface ConsoleListPaneProps {
  /** The area's name. */
  readonly title: string;
  /** The ways to narrow what is listed, beside the title: a segmented control, a search. */
  readonly tools?: ReactNode;
  /** The area's main action: invite, add a domain. */
  readonly action?: ReactNode;
  readonly children: ReactNode;
}

/** The middle of the console: the area's name, its tools and what it lists. */
export function ConsoleListPane({ title, tools, action, children }: ConsoleListPaneProps): ReactNode {
  const stacked = useStacked();
  return (
    <section className="cl-console-list-pane" aria-label={title}>
      <div className="cl-console-list-top">
        <div className="cl-console-list-heading">
          <h2 className="cl-console-title" hidden={stacked}>
            {title}
          </h2>
          {action}
        </div>
        {tools !== undefined && <div className="cl-console-tools">{tools}</div>}
      </div>
      <div className="cl-console-list-body">{children}</div>
    </section>
  );
}

/** A labelled value in a detail pane: "Role", "Owner". */
export function Fact({ label, children }: { readonly label: string; readonly children: ReactNode }): ReactNode {
  return (
    <div className="cl-console-fact">
      <dt className="cl-console-fact-label">{label}</dt>
      <dd className="cl-console-fact-value">{children}</dd>
    </div>
  );
}

/** A titled group in a detail pane or a page. */
export function ConsoleSection({ title, action, children }: { readonly title: string; readonly action?: ReactNode; readonly children: ReactNode }): ReactNode {
  return (
    <section className="cl-console-section" aria-label={title}>
      <div className="cl-console-section-head">
        <h3 className="cl-console-section-title">{title}</h3>
        {action}
      </div>
      {children}
    </section>
  );
}
