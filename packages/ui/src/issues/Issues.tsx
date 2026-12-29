/**
 * The Issues app (spec 8.11, decision 0104), after `phase-2-issues.png` and its triage and board
 * mockups: a list's views, milestones and components on the left, its issues as a table or a
 * board in the middle, and the issue chosen on the right.
 */

import { Archive, Ellipsis, Flag, Layers, ListPlus, MessageSquare, Milestone as MilestoneIcon, Pencil, Plus, Puzzle, UserCheck, UserRound, UserX } from "lucide-react";
import { createContext, useContext, type ReactNode } from "react";
import { Button as AriaButton, Header, ListBox, ListBoxItem, ListBoxSection } from "react-aria-components";

import { Avatar } from "../avatar/Avatar.tsx";
import { Badge, type BadgeTone } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { FilterMenu } from "../chip/FilterChip.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { Menu, MenuItem, MenuTrigger } from "../menu/Menu.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { ProgressBar } from "../progress/Progress.tsx";
import { SearchField } from "../search-field/SearchField.tsx";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { Select } from "../select/Select.tsx";
import { useColumn, useStacked } from "../shell/Column.tsx";
import { PaneStack, type PhonePanes } from "../shell/Stack.tsx";
import { Table, TableBody, TableCell, TableColumn, TableHeader, TableRow } from "../table/Table.tsx";
import { boardColumns, placeKey, placeOf } from "./places.ts";
import { SEVERITIES, type IssueFilterChoice, type IssueList, type IssueMilestone, type IssuePlace, type IssueSummary, type IssueView } from "./types.ts";

import "../chat/conversation-nav.css";
import "./issues.css";

type Strings = ReturnType<typeof useStrings>;

/** A status in words; one the app does not know is shown as it came. */
export function statusWords(t: Strings, status: string): string {
  switch (status) {
    case "triage":
      return t("issues-status-triage");
    case "open":
      return t("issues-status-open");
    case "progress":
      return t("issues-status-progress");
    case "fixed":
      return t("issues-status-fixed");
    case "wontfix":
      return t("issues-status-wontfix");
    default:
      return status;
  }
}

/** A severity in words: none is "Not set". */
export function severityWords(t: Strings, severity: string | null): string {
  switch (severity) {
    case null:
      return t("issues-severity-none");
    case "low":
      return t("issues-severity-low");
    case "medium":
      return t("issues-severity-medium");
    case "high":
      return t("issues-severity-high");
    case "critical":
      return t("issues-severity-critical");
    default:
      return severity;
  }
}

function statusTone(status: string): BadgeTone {
  switch (status) {
    case "triage":
      return "accent";
    case "progress":
      return "info";
    case "fixed":
      return "success";
    default:
      return "neutral";
  }
}

function severityTone(severity: string | null): BadgeTone {
  return severity === "high" || severity === "critical" ? "danger" : "neutral";
}

export function StatusBadge({ status }: { readonly status: string }): ReactNode {
  const t = useStrings();
  return <Badge tone={statusTone(status)}>{statusWords(t, status)}</Badge>;
}

/** An issue's severity, if it has one. */
export function SeverityBadge({ severity }: { readonly severity: string | null }): ReactNode {
  const t = useStrings();
  return severity === null ? null : <Badge tone={severityTone(severity)}>{severityWords(t, severity)}</Badge>;
}

/** Whether the Issues layout around this is narrow. */
const NarrowContext = createContext(false);

export function useIssuesNarrow(): boolean {
  const stacked = useStacked();
  return useContext(NarrowContext) || stacked;
}

export interface IssuesLayoutProps {
  readonly nav: ReactNode;
  readonly list: ReactNode;
  readonly detail: ReactNode;
  /** Whether an issue is open: in a narrow column it then takes the list's place. */
  readonly reading: boolean;
  /** On the iPhone: the three as screens, each over the one before (decision 0120). */
  readonly phone?: PhonePanes;
}

/**
 * In a wide column, the list's places, its issues and the issue chosen; in a narrow one, the
 * issues or the issue, with the places in the column's navigator.
 */
export function IssuesLayout({ nav, list, detail, reading, phone }: IssuesLayoutProps): ReactNode {
  const { narrow, pair, phone: onPhone } = useColumn();
  if (onPhone && phone !== undefined) {
    return (
      <NarrowContext.Provider value>
        <PaneStack nav={nav} list={list} detail={detail} reading={reading} phone={phone} />
      </NarrowContext.Provider>
    );
  }
  if (pair) {
    // Two panes: the issues beside the one chosen, with the list's places in the column's title.
    return (
      <div className="cl-issues cl-issues-pair">
        <div className="cl-issues-list">{list}</div>
        <div className="cl-issues-detail">{detail}</div>
      </div>
    );
  }
  if (narrow) {
    return (
      <NarrowContext.Provider value>
        <div className="cl-issues cl-issues-narrow">{reading ? detail : list}</div>
      </NarrowContext.Provider>
    );
  }
  return (
    <div className="cl-issues">
      <div className="cl-issues-nav">{nav}</div>
      <div className="cl-issues-list">{list}</div>
      <div className="cl-issues-detail">{detail}</div>
    </div>
  );
}

/** A place's name: a view's, a milestone's or a component's. */
export function placeName(t: Strings, place: IssuePlace, list: IssueList | null): string {
  switch (place.kind) {
    case "view":
      return viewName(t, place.view);
    case "milestone":
      return list?.milestones.find((m) => m.id === place.id)?.name ?? t("issues-milestone-gone");
    case "component":
      return place.name;
  }
}

function viewName(t: Strings, view: IssueView): string {
  switch (view) {
    case "triage":
      return t("issues-view-triage");
    case "open":
      return t("issues-view-open");
    case "mine":
      return t("issues-view-mine");
    case "unassigned":
      return t("issues-view-unassigned");
    case "closed":
      return t("issues-view-closed");
  }
}

export interface IssueNavProps {
  /** The lists the user can see; with more than one, the nav chooses between them. */
  readonly lists: readonly IssueList[];
  readonly list: IssueList;
  readonly onList: (list: string) => void;
  readonly place: IssuePlace;
  readonly onSelect: (place: IssuePlace) => void;
  readonly onFile: () => void;
  /** Makes a list; without it, none can be made here. */
  readonly onNewList?: () => void;
  /** Changes this list, its components and milestones, for those who may. */
  readonly onEditList?: () => void;
}

/** A list's views, its milestones with how many issues each has open, and its components. */
export function IssueNav({ lists, list, onList, place, onSelect, onFile, onNewList, onEditList }: IssueNavProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  const views: readonly [IssueView, typeof Flag, number][] = [
    ["triage", Flag, list.counts.triage],
    ["open", Layers, list.counts.open + list.counts.progress],
    ["mine", UserCheck, list.assignedToMe],
    ["unassigned", UserX, list.unassigned],
    ["closed", Archive, 0],
  ];
  const row = (p: IssuePlace, Icon: typeof Flag, name: string, count: number, attention = false): ReactNode => {
    const key = placeKey(p);
    return (
      <ListBoxItem key={key} id={key} textValue={name} className="cl-nav-row" data-unread={attention || undefined}>
        <Icon className="cl-nav-icon" aria-hidden="true" focusable="false" />
        <span className="cl-nav-name">{name}</span>
        {count > 0 && (
          <span className="cl-nav-count" data-mentions={attention || undefined} aria-label={t("issues-nav-count", { count })}>
            {count}
          </span>
        )}
      </ListBoxItem>
    );
  };
  const milestones = list.milestones.filter((m) => !m.closed || (place.kind === "milestone" && place.id === m.id));
  const manage = onNewList !== undefined || onEditList !== undefined;
  return (
    <nav className="cl-nav cl-issues-nav-pane" aria-label={t("issues-nav")}>
      <div className="cl-issues-nav-top">
        {lists.length > 1 ? (
          <Select label={t("issues-nav-list")} hideLabel selectedKey={list.id} onSelectionChange={(key) => key !== null && onList(String(key))}>
            {lists.map((l) => (
              <Option key={l.id} id={l.id}>
                {l.name}
              </Option>
            ))}
          </Select>
        ) : (
          <span className="cl-issues-nav-title">{list.name}</span>
        )}
        {manage && (
          <MenuTrigger>
            <AriaButton className="cl-button" data-variant="quiet" data-icon-only aria-label={t("issues-list-actions")}>
              <Ellipsis className="cl-button-icon" aria-hidden="true" focusable="false" />
            </AriaButton>
            <Menu aria-label={t("issues-list-actions")}>
              {onEditList !== undefined && (
                <MenuItem id="edit" icon={Pencil} onAction={onEditList}>
                  {t("issues-edit-list")}
                </MenuItem>
              )}
              {onNewList !== undefined && (
                <MenuItem id="new" icon={ListPlus} onAction={onNewList}>
                  {t("issues-new-list")}
                </MenuItem>
              )}
            </Menu>
          </MenuTrigger>
        )}
      </div>
      {/* In iOS's stack filing an issue is the compose item of the system's bar (decision 0128). */}
      {!stacked && (
        <div className="cl-issues-nav-file">
          <Button variant="primary" icon={Plus} onPress={onFile}>
            {t("issues-file")}
          </Button>
        </div>
      )}
      <ListBox
        className="cl-nav-list"
        aria-label={t("issues-nav-places", { list: list.name })}
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={stacked ? [] : [placeKey(place)]}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          const found = key === undefined ? null : placeOf(String(key));
          if (found !== null) onSelect(found);
        }}
      >
        <ListBoxSection id="views" className="cl-nav-section">
          <Header className="cl-nav-heading">{t("issues-nav-views")}</Header>
          {views.map(([view, Icon, count]) => row({ kind: "view", view }, Icon, viewName(t, view), count, view === "triage" && count > 0))}
        </ListBoxSection>
        {milestones.length > 0 && (
          <ListBoxSection id="milestones" className="cl-nav-section">
            <Header className="cl-nav-heading">{t("issues-nav-milestones")}</Header>
            {milestones.map((m) => row({ kind: "milestone", id: m.id }, MilestoneIcon, m.name, m.open))}
          </ListBoxSection>
        )}
        {list.componentCounts.length > 0 && (
          <ListBoxSection id="components" className="cl-nav-section">
            <Header className="cl-nav-heading">{t("issues-nav-components")}</Header>
            {list.componentCounts.map((c) => row({ kind: "component", name: c.name }, Puzzle, c.name, c.open))}
          </ListBoxSection>
        )}
      </ListBox>
    </nav>
  );
}

export type IssueLayoutKind = "list" | "board";

export interface IssueListPaneProps {
  /** What the list is: "All open", "Release 0.3". */
  readonly title: string;
  readonly layout: IssueLayoutKind;
  readonly onLayout: (layout: IssueLayoutKind) => void;
  /** The words searched for. */
  readonly search: string;
  readonly onSearch: (text: string) => void;
  /** The milestone shown, with how far it has come. */
  readonly milestone?: IssueMilestone;
  /** The filters, as chips under the title. */
  readonly filters: ReactNode;
  /** The issues, as a table or a board. */
  readonly children: ReactNode;
}

/** The middle of the screen: what is shown, how, and the issues. */
export function IssueListPane({ title, layout, onLayout, search, onSearch, milestone, filters, children }: IssueListPaneProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  const total = milestone === undefined ? 0 : milestone.open + milestone.done;
  // In iOS's stack the system's bar names what is shown (decision 0127).
  const stacked = useStacked();
  return (
    <section className="cl-issues-list-pane" aria-label={title} data-stacked={stacked || undefined}>
      <div className="cl-issues-list-top">
        <div className="cl-issues-list-heading">
          <h2 className="cl-issues-list-title" hidden={stacked}>
            {title}
          </h2>
          <SegmentedControl
            aria-label={t("issues-layout")}
            options={[
              { id: "list", label: t("issues-layout-list") },
              { id: "board", label: t("issues-layout-board") },
            ]}
            value={layout}
            onChange={(id) => onLayout(id === "board" ? "board" : "list")}
          />
          <div className="cl-issues-list-search">
            <SearchField label={t("issues-filter")} hideLabel placeholder={t("issues-filter")} value={search} onChange={onSearch} />
          </div>
        </div>
        {milestone !== undefined && (
          <div className="cl-issues-milestone">
            <ProgressBar
              label={milestone.closed ? t("issues-milestone-closed") : milestone.due === null ? t("issues-milestone-no-due") : t("issues-milestone-due", { date: words.date(dueDate(milestone.due)) })}
              value={milestone.done}
              maxValue={Math.max(total, 1)}
              valueLabel={t("issues-milestone-progress", { done: milestone.done, total })}
            />
          </div>
        )}
        <div className="cl-issues-filters">{filters}</div>
      </div>
      <div className="cl-issues-list-body">{children}</div>
    </section>
  );
}

/** A due date, `2026-12-04`, as that day where the person is. */
export function dueDate(due: string): Date {
  const [y, m, d] = due.split("-").map(Number);
  return new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1);
}

const ANY = "any";
const NONE = "none";

export interface IssueFiltersProps {
  readonly place: IssuePlace;
  readonly list: IssueList;
  readonly choice: IssueFilterChoice;
  readonly onChange: (choice: IssueFilterChoice) => void;
}

/**
 * The list's filters as they stand: severity, and the component and milestone unless the list
 * is one. Each chip opens a menu of its choices.
 */
export function IssueFilters({ place, list, choice, onChange }: IssueFiltersProps): ReactNode {
  const t = useStrings();
  const severityLabel = choice.severity === null ? t("issues-filter-severity-any") : t("issues-filter-severity", { severity: severityWords(t, choice.severity === NONE ? null : choice.severity) });
  const milestoneName = (id: string): string => (id === NONE ? t("issues-no-milestone") : (list.milestones.find((m) => m.id === id)?.name ?? t("issues-milestone-gone")));
  return (
    <>
      <FilterMenu
        name={t("issues-field-severity")}
        label={severityLabel}
        on={choice.severity !== null}
        selected={choice.severity ?? ANY}
        options={[{ id: ANY, label: t("issues-filter-any") }, ...SEVERITIES.map((s) => ({ id: s, label: severityWords(t, s) })), { id: NONE, label: t("issues-severity-none") }]}
        onChange={(id) => onChange({ ...choice, severity: id === ANY ? null : id })}
      />
      {place.kind !== "component" && list.components.length > 0 && (
        <FilterMenu
          name={t("issues-field-component")}
          label={choice.component === null ? t("issues-filter-component-any") : t("issues-filter-component", { component: choice.component })}
          on={choice.component !== null}
          selected={choice.component ?? ANY}
          options={[{ id: ANY, label: t("issues-filter-any") }, ...list.components.map((c) => ({ id: c, label: c }))]}
          onChange={(id) => onChange({ ...choice, component: id === ANY ? null : id })}
        />
      )}
      {place.kind !== "milestone" && list.milestones.length > 0 && (
        <FilterMenu
          name={t("issues-field-milestone")}
          label={choice.milestone === null ? t("issues-filter-milestone-any") : t("issues-filter-milestone", { milestone: milestoneName(choice.milestone) })}
          on={choice.milestone !== null}
          selected={choice.milestone ?? ANY}
          options={[{ id: ANY, label: t("issues-filter-any") }, ...list.milestones.map((m) => ({ id: m.id, label: m.name })), { id: NONE, label: t("issues-no-milestone") }]}
          onChange={(id) => onChange({ ...choice, milestone: id === ANY ? null : id })}
        />
      )}
    </>
  );
}

/** What a list with no issues says: why it is empty, for the place shown and whether words are searched for. */
export function emptyWords(t: Strings, place: IssuePlace, searching: boolean): string {
  if (searching) return t("issues-empty-search");
  if (place.kind === "view" && place.view === "triage") return t("issues-empty-triage");
  if (place.kind === "view" && place.view === "mine") return t("issues-empty-mine");
  return t("issues-empty");
}

export interface IssueTableProps {
  readonly issues: readonly IssueSummary[];
  readonly selected: string | null;
  readonly onSelect: (issue: IssueSummary) => void;
  /** What the list says when it has no issues. */
  readonly empty: string;
}

/** The issues as a table: number, title and component, status, severity and assignee. */
export function IssueTable({ issues, selected, onSelect, empty }: IssueTableProps): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  if (issues.length === 0) return <p className="cl-issues-empty">{empty}</p>;
  return (
    <Table
      aria-label={t("issues-title")}
      selectionMode="single"
      selectionBehavior="replace"
      selectedKeys={selected === null ? [] : [selected]}
      onSelectionChange={(keys) => {
        if (keys === "all") return;
        const [key] = keys;
        const found = issues.find((i) => i.id === key);
        if (found !== undefined) onSelect(found);
      }}
    >
      <TableHeader>
        <TableColumn id="key">{t("issues-column-key")}</TableColumn>
        <TableColumn id="title" isRowHeader>
          {t("issues-column-title")}
        </TableColumn>
        <TableColumn id="status">{t("issues-column-status")}</TableColumn>
        <TableColumn id="severity">{t("issues-column-severity")}</TableColumn>
        <TableColumn id="assignee">{t("issues-column-assignee")}</TableColumn>
      </TableHeader>
      <TableBody>
        {issues.map((issue) => {
          const assignee = issue.assignee === null ? null : person(issue.assignee);
          return (
            <TableRow key={issue.id} id={issue.id} textValue={`${issue.key} ${issue.title}`}>
              <TableCell>
                <span className="cl-issues-key">{issue.key}</span>
              </TableCell>
              <TableCell>
                <span className="cl-issues-row-title" data-pending={issue.pending || undefined}>
                  {issue.title}
                </span>
                {issue.component !== null && <span className="cl-issues-row-component">{issue.component}</span>}
              </TableCell>
              <TableCell>
                <StatusBadge status={issue.status} />
              </TableCell>
              <TableCell>
                <SeverityBadge severity={issue.severity} />
              </TableCell>
              <TableCell>
                {assignee === null ? (
                  <UserRound className="cl-issues-nobody" role="img" aria-label={t("issues-unassigned")} />
                ) : (
                  <Avatar name={assignee.name} color={assignee.color} size="small" />
                )}
              </TableCell>
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}

/** The issues as a board, by status (spec 8.11): open, in progress, fixed. */
export function IssueBoard({ issues, selected, onSelect }: { readonly issues: readonly IssueSummary[]; readonly selected: string | null; readonly onSelect: (issue: IssueSummary) => void }): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const columns = boardColumns(issues.map((i) => i.status));
  return (
    <div className="cl-issues-board">
      {columns.map((status) => {
        const shown = issues.filter((i) => i.status === status);
        return (
          <section key={status} className="cl-issues-board-column" aria-label={statusWords(t, status)}>
            <h3 className="cl-issues-board-heading">
              {statusWords(t, status)}
              <span className="cl-issues-board-count">{shown.length}</span>
            </h3>
            {shown.length === 0 && <p className="cl-issues-board-empty">{t("issues-board-empty")}</p>}
            <ul className="cl-issues-cards">
              {shown.map((issue) => {
                const assignee = issue.assignee === null ? null : person(issue.assignee);
                return (
                  <li key={issue.id}>
                    <button type="button" className="cl-issues-card" aria-pressed={issue.id === selected} data-selected={issue.id === selected || undefined} onClick={() => onSelect(issue)}>
                      <span className="cl-issues-key">{issue.key}</span>
                      <span className="cl-issues-card-title">{issue.title}</span>
                      <span className="cl-issues-card-foot">
                        <SeverityBadge severity={issue.severity} />
                        {issue.comments > 0 && (
                          <Badge tone="neutral" icon={MessageSquare}>
                            {t("issues-comments-count", { count: issue.comments })}
                          </Badge>
                        )}
                        <span className="cl-issues-card-gap" />
                        {assignee !== null && <Avatar name={assignee.name} color={assignee.color} size="small" />}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

export interface IssuesEmptyProps {
  /** Makes the first list; without it, the user can make none and waits to be given one. */
  readonly onNewList?: () => void;
}

/** Before there is a list: what Issues is, and the button to make one. */
export function IssuesEmpty({ onNewList }: IssuesEmptyProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-issues-start">
      <h2 className="cl-issues-start-title">{t("issues-start-title")}</h2>
      <p className="cl-issues-start-body">{t(onNewList === undefined ? "issues-start-wait" : "issues-start-body")}</p>
      {onNewList !== undefined && (
        <Button variant="primary" icon={ListPlus} onPress={onNewList}>
          {t("issues-start-make")}
        </Button>
      )}
    </div>
  );
}
