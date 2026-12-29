/**
 * The Phase 2 mockup of the Issues app (plan step 2, decision 0093; spec 8.11), after
 * `phase-2-issues.png`, `phase-2-issues-triage.png` and `phase-2-issues-board.png`: the open
 * issues with one chosen, the board for a milestone, and an issue waiting for triage. The whole
 * window from the real shell, with the app's real parts. Invented people and issues, at Chat's
 * fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { IssueCommentBox } from "../issues/IssueSheets.tsx";
import { IssueDetail } from "../issues/IssueDetail.tsx";
import { IssueBoard, IssueFilters, IssueListPane, IssueNav, IssuesLayout, IssueTable, placeName, type IssueLayoutKind } from "../issues/Issues.tsx";
import { comments, descriptions, handlers, histories, issues, list, noFiles, people, reports, triage } from "../issues/fixtures.tsx";
import { NO_FILTER, isDone, type IssueFilterChoice, type IssuePlace } from "../issues/types.ts";
import { useStrings } from "../l10n/Strings.tsx";
import type { Device } from "../shell/types.ts";
import { layoutOf, MockWindow, sized, usePhoneScreens, withPeople, type PhoneScreen } from "./fixtures.tsx";

function IssuesWindow({
  start,
  layout: startLayout,
  chosen: startChosen,
  device = "mac",
  platform,
  screen = "chosen",
}: {
  readonly start: IssuePlace;
  readonly layout: IssueLayoutKind;
  readonly chosen: string;
  readonly device?: Device;
  readonly platform?: Device;
  readonly screen?: PhoneScreen;
}): ReactNode {
  const t = useStrings();
  const [place, setPlace] = useState<IssuePlace>(start);
  const [layout, setLayout] = useState<IssueLayoutKind>(startLayout);
  const [chosen, setChosen] = useState(startChosen);
  const [choice, setChoice] = useState<IssueFilterChoice>(NO_FILTER);
  const triaging = place.kind === "view" && place.view === "triage";
  const milestone = place.kind === "milestone" ? list.milestones.find((m) => m.id === place.id) : undefined;
  const shown = triaging ? triage : milestone !== undefined ? issues.filter((i) => i.milestone === milestone.id) : issues.filter((i) => !isDone(i.status));
  const open = [...issues, ...triage].find((i) => i.id === chosen);
  const title = placeName(t, place, list);
  const screens = usePhoneScreens(device, screen, "Issues", title, { ownBack: true, placesTitled: true, listTitled: true });
  const choose = (id: string): void => {
    setChosen(id);
    screens.toChosen();
  };
  const nav = (
    <IssueNav
      lists={[list]}
      list={list}
      onList={fn()}
      place={place}
      onSelect={(to) => {
        setPlace(to);
        screens.toList();
      }}
      onFile={fn()}
      onNewList={fn()}
      onEditList={fn()}
    />
  );
  const view = (
    <IssuesLayout
      nav={nav}
      list={
        <IssueListPane
          title={title}
          layout={layout}
          onLayout={setLayout}
          search={choice.text}
          onSearch={(text) => setChoice({ ...choice, text })}
          {...(milestone === undefined ? {} : { milestone })}
          filters={<IssueFilters place={place} list={list} choice={choice} onChange={setChoice} />}
        >
          {layout === "board" ? (
            <IssueBoard issues={shown} selected={chosen} onSelect={(i) => choose(i.id)} />
          ) : (
            <IssueTable issues={shown} selected={chosen} onSelect={(i) => choose(i.id)} empty={t("issues-empty")} />
          )}
        </IssueListPane>
      }
      detail={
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
            on={{ ...handlers, onBack: screens.phone.onList }}
            composer={<IssueCommentBox files={noFiles} onSend={fn()} />}
            {...(reports[open.id] === undefined ? {} : { reports: reports[open.id] })}
          />
        )
      }
      reading={screens.reading}
      phone={screens.phone}
    />
  );
  return <MockWindow device={device} {...(platform === undefined ? {} : { platform })} open="issues" view={{ title, navigator: nav, ownBar: true, content: view }} />;
}

const meta = {
  title: "Mockups/Issues",
  decorators: [withPeople],
  // The page's own shell, which iOS never draws (decision 0126): Dynamic Type's 200% is checked
  // in the system shell's stories, which are what iOS shows (decision 0155).
  parameters: { frame: false, largeText: false, sizeClasses: ["mac"], everyMode: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** The open issues as a table, with BUG-142 chosen: its fields, comments and history. */
export const AllOpen: Story = {
  render: () => <IssuesWindow start={{ kind: "view", view: "open" }} layout="list" chosen="i142" />,
  play: async ({ canvas }) => {
    const detail = canvas.getByRole("region", { name: "BUG-142 Sync stalls after the Mac wakes from sleep" });
    await expect(within(detail).getByText("2 comments", { selector: "h3" })).toBeInTheDocument();
    await expect(within(detail).getByText("Lena Marsh filed it")).toBeInTheDocument();
  },
};

/** Release 0.3 as a board, by status, with how far the milestone has come. */
export const MilestoneBoard: Story = {
  render: () => <IssuesWindow start={{ kind: "milestone", id: "m03" }} layout="board" chosen="i133" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: /^Due / })).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: /^BUG-128 Attachments over 2 GB/ }));
    await expect(canvas.getByRole("region", { name: "BUG-128 Attachments over 2 GB start again at 99%" })).toBeInTheDocument();
  },
};

/** An issue just filed, waiting for a severity and an assignee. */
export const Triage: Story = {
  render: () => <IssuesWindow start={{ kind: "view", view: "triage" }} layout="list" chosen="i155" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Needs triage.")).toBeInTheDocument();
  },
};
