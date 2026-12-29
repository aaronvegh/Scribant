import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { withChat } from "../chat/fixtures.tsx";
import { bug142, bug151, comments, descriptions, handlers, histories, list, noFiles, otherList, people, reports, spaces } from "./fixtures.tsx";
import { IssueDetail } from "./IssueDetail.tsx";
import { IssueCommentBox, IssueListSheet, IssueSheet } from "./IssueSheets.tsx";
import { IssueFilters, IssueNav, IssuesEmpty, IssueTable } from "./Issues.tsx";
import { NO_FILTER, type IssueFilterChoice, type IssuePlace } from "./types.ts";

const meta = {
  title: "Issues/Parts",
  decorators: [withChat],
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** With more than one list, the top of the sidebar chooses between them. */
export const NavWithLists: Story = {
  parameters: { surface: "tile" },
  render: function Render() {
    const [place, setPlace] = useState<IssuePlace>({ kind: "view", view: "open" });
    return <IssueNav lists={[list, otherList]} list={list} onList={fn()} place={place} onSelect={setPlace} onFile={fn()} onNewList={fn()} onEditList={fn()} />;
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: /Harbor bugs/ })).toBeInTheDocument();
    // Release 0.2 is closed: it is not listed.
    await expect(canvas.queryByRole("option", { name: /Release 0\.2/ })).toBeNull();
    await userEvent.click(canvas.getByRole("option", { name: /Needs triage/ }));
    await expect(canvas.getByRole("option", { name: /Needs triage/ })).toHaveAttribute("aria-selected", "true");
  },
};

/** Each filter chip opens a menu of its choices; one chosen turns the chip on. */
export const FilterMenus: Story = {
  parameters: { surface: "tile", overlay: true },
  render: function Render() {
    const [choice, setChoice] = useState<IssueFilterChoice>(NO_FILTER);
    return (
      <div className="cl-issues-filters">
        <IssueFilters place={{ kind: "view", view: "open" }} list={list} choice={choice} onChange={setChoice} />
      </div>
    );
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Severity: any" }));
    await userEvent.click(await within(document.body).findByRole("menuitemradio", { name: "High" }));
    await expect(canvas.getByRole("button", { name: "Severity: High" })).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Component: any" }));
    await expect(await within(document.body).findByRole("menuitemradio", { name: "Any" })).toHaveAttribute("aria-checked", "true");
  },
};

/** A view with nothing in it. */
export const EmptyTable: Story = {
  parameters: { surface: "tile" },
  render: () => <IssueTable issues={[]} selected={null} onSelect={fn()} empty="Nothing needs triage." />,
};

/** Before there is a list, for someone who can make one. */
export const Start: Story = {
  render: () => <IssuesEmpty onNewList={fn()} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Make an Issue List" })).toBeInTheDocument();
  },
};

/** Before there is a list, for someone who can make none. */
export const StartWaiting: Story = {
  render: () => <IssuesEmpty />,
};

/** An issue the user may not change, its history not loaded while offline: the fields are shown but cannot be changed, and Reopen is not offered. */
export const DetailReadOnly: Story = {
  parameters: { surface: "tile" },
  render: () => (
      <IssueDetail
        issue={bug151}
        description={null}
        attachments={[]}
        comments={[]}
        list={list}
        history={{ kind: "offline" }}
        people={people}
        mayEdit={false}
        mayComment={false}
        on={handlers}
        composer={null}
      />
    ),
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("button", { name: "Reopen" })).toBeNull();
    await expect(canvas.getByText("Its history shows when you're online.")).toBeInTheDocument();
  },
};

/** A comment of the user's own being changed, in its place. */
export const EditingAComment: Story = {
  parameters: { surface: "tile" },
  render: () => (
      <IssueDetail
        issue={bug142}
        description={descriptions[bug142.id] ?? null}
        attachments={[]}
        comments={comments[bug142.id] ?? []}
        list={list}
        history={{ kind: "shown", events: histories[bug142.id] ?? [] }}
        people={people}
        mayEdit
        mayComment
        on={handlers}
        composer={<IssueCommentBox files={noFiles} onSend={fn()} />}
        editing={{
          comment: "c2",
          editor: <IssueCommentBox files={noFiles} initial={comments[bug142.id]?.[1]?.body} editing onSend={fn()} onCancel={fn()} />,
        }}
      />
    ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Save" })).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
  },
};

/** Filing an issue: its title, then its component and what happened. */
export const FileAnIssue: Story = {
  parameters: { overlay: true },
  render: () => <IssueSheet isOpen onOpenChange={fn()} list={list} files={noFiles} onSubmit={fn()} />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "File an issue in Harbor bugs" });
    const file = within(sheet).getAllByRole("button", { name: "File" })[0];
    await expect(file).toBeDisabled();
    await userEvent.type(within(sheet).getByRole("textbox", { name: "Title" }), "Sync stalls on wake");
    await expect(file).toBeEnabled();
  },
};

/** Changing an issue's title and description. */
export const EditAnIssue: Story = {
  parameters: { overlay: true },
  render: () => <IssueSheet isOpen onOpenChange={fn()} list={list} initial={{ title: "Sync stalls after the Mac wakes from sleep", description: descriptions["i142"] }} files={noFiles} onSubmit={fn()} />,
};

/** A new list: its space, name, key (from the name, until typed), description and components. */
export const NewList: Story = {
  parameters: { overlay: true },
  render: () => <IssueListSheet isOpen onOpenChange={fn()} spaces={spaces} onCreate={fn()} onSave={fn()} />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "New Issue List" });
    await userEvent.type(within(sheet).getByRole("textbox", { name: "Name" }), "Harbor bugs");
    await expect(within(sheet).getByRole("textbox", { name: "Key" })).toHaveValue("HB");
    await userEvent.click(within(sheet).getByRole("button", { name: "Add Component" }));
    await userEvent.type(within(sheet).getByRole("textbox", { name: "Component 1" }), "Sync engine");
    await expect(within(sheet).getByRole("button", { name: "Create" })).toBeEnabled();
  },
};

/** Changing a list, with its milestones: each named, due when it is, and closed once done. */
export const EditList: Story = {
  parameters: { overlay: true },
  render: () => <IssueListSheet isOpen onOpenChange={fn()} spaces={spaces} list={list} onCreate={fn()} onSave={fn()} />,
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Edit Harbor bugs" });
    await expect(within(sheet).getAllByRole("checkbox", { name: "Closed" })[0]).toBeChecked();
  },
};

/** The support tickets that report it (decision 0106): how many customers wait, each ticket with its
 * customer, and one whose mail the user cannot read. A ticket opens in Mail. */
export const ReportedByCustomers: Story = {
  parameters: { surface: "tile" },
  render: () => (
    <IssueDetail
      issue={bug142}
      description={descriptions[bug142.id] ?? null}
      attachments={[]}
      comments={[]}
      list={list}
      history={{ kind: "shown", events: [] }}
      people={people}
      mayEdit
      mayComment
      on={handlers}
      composer={null}
      {...(reports[bug142.id] === undefined ? {} : { reports: reports[bug142.id] })}
    />
  ),
  play: async ({ canvas }) => {
    const section = canvas.getByRole("region", { name: "Reported by customers" });
    await expect(within(section).getByText("3 customers are waiting on this")).toBeInTheDocument();
    await expect(within(section).getByText("A customer")).toBeInTheDocument();
    await userEvent.click(within(section).getByRole("button", { name: "Dana Whitfield: open SUPPORT-318 in Mail" }));
    await expect(reports[bug142.id]?.onOpen).toHaveBeenCalledWith("t1");
  },
};

/** Fixed: nobody waits any longer, so it says how many reported it. */
export const ReportedAndFixed: Story = {
  parameters: { surface: "tile" },
  render: () => (
    <IssueDetail
      issue={bug151}
      description={null}
      attachments={[]}
      comments={[]}
      list={list}
      history={{ kind: "shown", events: [] }}
      people={people}
      mayEdit
      mayComment
      on={handlers}
      composer={null}
      {...(reports[bug151.id] === undefined ? {} : { reports: reports[bug151.id] })}
    />
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("1 customer reported this")).toBeInTheDocument();
  },
};
