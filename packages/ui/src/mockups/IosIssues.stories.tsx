/**
 * Issues on iOS, as the touch idiom draws it (decision 0132), after Chat's approved mockups: the
 * lists and views, the open issues, an issue, and a milestone's board as a list grouped by status.
 * The page is the real shell inside the system's, with Issues' real parts in their touch forms;
 * the bars round it are a stand-in for the system's (`system-frame/fixtures.tsx`). Invented
 * people and issues, at Chat's fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useMemo, useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor } from "storybook/test";

import { IssueCommentBox } from "../issues/IssueSheets.tsx";
import { IssueDetail } from "../issues/IssueDetail.tsx";
import { IssueBoard, IssueFilters, IssueListPane, IssueNav, IssueTable, type IssueLayoutKind } from "../issues/Issues.tsx";
import { comments, descriptions, handlers, histories, issues, list, noFiles, people, reports } from "../issues/fixtures.tsx";
import { NO_FILTER, isDone, type IssuePlace } from "../issues/types.ts";
import { renderSampleApp, sampleSwitcher } from "../shell/fixtures.tsx";
import { Shell, useShellState, type AppLevel, type AppView } from "../shell/Shell.tsx";
import type { SystemChrome } from "../shell/system.ts";
import type { Device, ShellApp } from "../shell/types.ts";
import { SystemFrame, useStandIn, type FrameArrangement, type FrameBars } from "../system-frame/fixtures.tsx";
import { apps, unread, withPeople } from "./fixtures.tsx";

const pinned = apps.map((app) => app.id);

/**
 * What the Mac's buttons under an issue's fields do, under touch in the system's bar's "…" menu,
 * as a mail's are (decision 0130): its fields stay on the page, to be changed where they are.
 */
const issueMenu = [
  { id: "fixed", title: "Mark Fixed", run: fn() },
  { id: "take", title: "Assign to Me", run: fn() },
  { id: "edit", title: "Edit…", run: fn() },
  { id: "discuss", title: "Discuss in Chat", run: fn() },
];

type Place = "places" | "list" | "issue";
/** The open issues, or Release 0.3's board. */
type Shown = "open" | "milestone";

const openPlace: IssuePlace = { kind: "view", view: "open" };
const milestonePlace: IssuePlace = { kind: "milestone", id: "m03" };
const release03 = list.milestones.find((m) => m.id === "m03");

interface ScreenProps {
  readonly bars: FrameBars;
  readonly arrangement?: FrameArrangement;
  readonly at: Place;
  readonly shown?: Shown;
  readonly device?: Device;
}

/** Issues' levels, as the app gives them to the shell (`IssuesApp.tsx`): the lists and views, the issues of one, then an issue. */
function issuesView(place: Place, shown: Shown, go: (place: Place) => void): AppView {
  const board = shown === "milestone";
  const where = board ? milestonePlace : openPlace;
  const rows = board ? issues.filter((i) => i.milestone === "m03") : issues.filter((i) => !isDone(i.status));
  const layout: IssueLayoutKind = board ? "board" : "list";
  const nav = <IssueNav lists={[list]} list={list} onList={fn()} place={where} onSelect={() => go("list")} onFile={fn()} onNewList={fn()} onEditList={fn()} />;
  const pane = (
    <IssueListPane
      title={board ? "Release 0.3" : "Open"}
      layout={layout}
      onLayout={fn()}
      search=""
      onSearch={fn()}
      {...(board && release03 !== undefined ? { milestone: release03 } : {})}
      filters={<IssueFilters place={where} list={list} choice={NO_FILTER} onChange={fn()} />}
    >
      {board ? (
        <IssueBoard issues={rows} selected={place === "issue" ? "i142" : null} onSelect={() => go("issue")} />
      ) : (
        <IssueTable issues={rows} selected={place === "issue" ? "i142" : null} onSelect={() => go("issue")} empty="No issues" />
      )}
    </IssueListPane>
  );
  const open = issues.find((i) => i.id === "i142");
  const detail =
    open === undefined ? null : (
      <IssueDetail
        issue={open}
        description={descriptions[open.id] ?? null}
        attachments={[]}
        comments={comments[open.id] ?? []}
        list={list}
        history={{ kind: "shown", events: histories[open.id] ?? [] }}
        people={people}
        mayEdit
        mayComment
        on={handlers}
        actions={false}
        composer={<IssueCommentBox files={noFiles} onSend={fn()} />}
        {...(reports[open.id] === undefined ? {} : { reports: reports[open.id] })}
      />
    );
  const levels: AppLevel[] = [{ id: "places", title: "Issues", content: nav }];
  if (place !== "places") levels.push({ id: `list.${shown}`, title: board ? "Release 0.3" : "Open", content: pane });
  if (place === "issue" && open !== undefined) levels.push({ id: "item.i142", title: open.key, content: detail, task: true, menu: issueMenu });
  return {
    title: levels.at(-1)?.title ?? "Issues",
    content: place === "places" ? nav : place === "list" ? pane : detail,
    levels: {
      levels,
      back: (depth, keepsChosen) => {
        if (depth < 2) go("places");
        else if (!keepsChosen) go("list");
      },
      location: place,
      go: (to) => go(to === "issue" || to === "places" ? to : "list"),
      nothing: "No issue chosen",
      create: { title: "New Issue", kind: "compose", run: fn() },
    },
  };
}

function Page({ chrome, role, columns, device, view }: { readonly chrome: SystemChrome; readonly role: "main" | "detail"; readonly columns: 1 | 2; readonly device: Device; readonly view: AppView }): ReactNode {
  const [state, dispatch] = useShellState(pinned, ["issues"]);
  const system = useMemo(() => ({ chrome, counts: unread, columns, role }), [chrome, columns, role]);
  const renderApp = (app: ShellApp): AppView => (app.id === "issues" ? view : renderSampleApp(app));
  return <Shell apps={apps} state={state} onAction={dispatch} switcher={{ ...sampleSwitcher, onSwitch: fn(), onAdd: fn(), onRemove: fn() }} device={device} system={system} onAsk={fn()} renderApp={renderApp} />;
}

function Screen({ bars, arrangement = "one", at, shown = "open", device = "iphone" }: ScreenProps): ReactNode {
  const standIn = useStandIn();
  const detailStandIn = useStandIn();
  const [place, setPlace] = useState<Place>(at);
  const view = issuesView(place, shown, setPlace);
  const two = arrangement !== "one";
  return (
    <SystemFrame
      standIn={standIn}
      bars={bars}
      arrangement={arrangement}
      apps={apps}
      {...(two ? { detail: <Page chrome={detailStandIn.chrome} role="detail" columns={2} device={device} view={view} /> } : {})}
    >
      <Page chrome={standIn.chrome} role="main" columns={two ? 2 : 1} device={device} view={view} />
    </SystemFrame>
  );
}

const meta = {
  title: "Mockups/iOS Issues",
  component: Screen,
  decorators: [withPeople],
  parameters: { frame: false, sizeClasses: ["iphone"], playSize: "iphone", everyMode: true },
  args: { bars: "bottom", at: "list" },
} satisfies Meta<typeof Screen>;

export default meta;

const twoPages = {
  pagesInOne: true,
  a11y: { config: { rules: [{ id: "landmark-no-duplicate-main", enabled: false }, { id: "landmark-unique", enabled: false }] } },
} as const;
type Story = StoryObj<typeof meta>;

/** Issues' first screen: the views, the milestones and the components of the list, as iOS's list. */
export const Places: Story = {
  args: { at: "places" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Release 0.3")).toBeVisible();
  },
};

/** The open issues, as iOS's list: each with its key, title, status and who has it. */
export const OpenIssues: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Sync stalls after the Mac wakes from sleep")).toBeVisible();
  },
};

/** Choosing an issue pushes it over the list, and the system's back button returns. */
export const OpeningAndBack: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByText("Sync stalls after the Mac wakes from sleep"));
    await expect(await canvas.findByRole("button", { name: "Back to Open" })).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Back to Open" }));
    await waitFor(() => expect(canvas.queryByRole("button", { name: "Back to Open" })).toBeNull());
  },
};

/** An issue: its fields, what it is about, the support tickets that report it, and its comments. */
export const AnIssue: Story = {
  args: { at: "issue" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Sync stalls after the Mac wakes from sleep" })).toBeVisible();
  },
};

/** Release 0.3's board, as a list grouped by status: a board's columns have no room on a phone. */
export const MilestoneBoard: Story = {
  args: { shown: "milestone" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Sync stalls after the Mac wakes from sleep")).toBeVisible();
  },
};

/** The iPhone Duo closed: the open issues, with the system's bars down the trailing side. */
export const DuoClosed: Story = {
  args: { bars: "side" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText("Sync stalls after the Mac wakes from sleep")).toBeVisible();
  },
};

/** The Duo opened like a book: the board beside the issue. */
export const DuoSideways: Story = {
  args: { bars: "side", arrangement: "beside", at: "issue", shown: "milestone" },
  parameters: { ...twoPages, sizeClasses: ["duo-sideways"], playSize: "duo-sideways" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Sync stalls after the Mac wakes from sleep" })).toBeVisible();
  },
};

/** The iPad on its side: the open issues beside the issue. */
export const IPadLandscape: Story = {
  args: { bars: "top", arrangement: "beside", at: "issue", device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad-landscape"], playSize: "ipad-landscape" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Sync stalls after the Mac wakes from sleep" })).toBeVisible();
  },
};

/** The iPad upright: the issue at the whole width, the list away. */
export const IPad: Story = {
  args: { bars: "top", arrangement: "over", at: "issue", device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad"], playSize: "ipad" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Sync stalls after the Mac wakes from sleep" })).toBeVisible();
  },
};
