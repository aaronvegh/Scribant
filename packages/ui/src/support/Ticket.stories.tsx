/**
 * A support ticket's parts in Mail (decision 0103): its fields, its marks in a list, the switch
 * between a reply and a note, and which tickets a list shows.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { JONAS, SAM, withChat } from "../chat/fixtures.tsx";
import { ReplyKindSwitch, TicketFields, TicketMarks, TicketViewPicker, type ReplyKind } from "./Ticket.tsx";
import type { Ticket, TicketView } from "./types.ts";

const open: Ticket = { number: 318, prefix: "SUPPORT", status: "open", priority: "high", assignee: null, issues: [] };

function Parts({ ticket, onStatus, onPriority, onClaim }: { readonly ticket: Ticket; readonly onStatus: () => void; readonly onPriority: () => void; readonly onClaim: (on: boolean) => void }): ReactNode {
  const [kind, setKind] = useState<ReplyKind>("reply");
  const [view, setView] = useState<TicketView>("all");
  return (
    <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", gap: "16px", maxInlineSize: "720px" }}>
      <TicketFields ticket={ticket} onStatus={onStatus} onPriority={onPriority} onClaim={onClaim} />
      <div style={{ display: "flex", gap: "6px" }}>
        <TicketMarks ticket={ticket} />
        <TicketMarks ticket={{ ...ticket, status: "new", priority: "urgent" }} />
        <TicketMarks ticket={{ ...ticket, status: "waiting", priority: "normal" }} />
        <TicketMarks ticket={{ ...ticket, status: "solved", priority: "low" }} />
      </div>
      <ReplyKindSwitch kind={kind} onKind={setKind} customer="dana@northwind.example" mailbox="support@" />
      <TicketViewPicker view={view} onView={setView} counts={{ all: 12, mine: 2, new: 1, open: 6, waiting: 4, solved: 1 }} />
    </div>
  );
}

const meta = {
  title: "Mail/Ticket",
  component: Parts,
  decorators: [withChat],
  parameters: { surface: "tile" },
  args: { ticket: open, onStatus: fn(), onPriority: fn(), onClaim: fn() },
} satisfies Meta<typeof Parts>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Nobody holds it: Take it claims it. The marks show each status, and a high or urgent priority. */
export const Unassigned: Story = {
  play: async ({ canvas, args }) => {
    const fields = canvas.getByRole("region", { name: "Ticket" });
    await expect(within(fields).getByText("SUPPORT-318")).toBeInTheDocument();
    await expect(within(fields).queryByText("Reports")).toBeNull();
    await userEvent.click(within(fields).getByRole("button", { name: "Take it" }));
    await expect(args.onClaim).toHaveBeenCalledWith(true);
  },
};

/** The user holds it: they can let it go. */
export const Mine: Story = {
  args: { ticket: { ...open, assignee: SAM } },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Let go" }));
    await expect(args.onClaim).toHaveBeenCalledWith(false);
  },
};

/** Someone else holds it: it shows who, and the user cannot take it from them. */
export const Theirs: Story = {
  args: { ticket: { ...open, assignee: JONAS, status: "waiting" } },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Jonas Weber")).toBeInTheDocument();
    await expect(canvas.queryByRole("button", { name: "Take it" })).toBeNull();
  },
};

/** The switch to a note says who sees it. */
export const WritingANote: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByText("To dana@northwind.example · goes outside your team, from support@")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("radio", { name: "Internal note" }));
    await expect(canvas.getByText("Seen only by the people in support@; never sent")).toBeInTheDocument();
  },
};

const BUG_142 = { id: "i142", key: "BUG-142", title: "Sync stalls after the Mac wakes", status: "progress", waiting: 3 };
const BUG_151 = { id: "i151", key: "BUG-151", title: "PDF export drops tables", status: "fixed", waiting: 1 };
const BUG_160 = { id: "i160", key: "BUG-160", title: "Search misses titles with accents", status: "open", waiting: 0 };

/** The issues a ticket reports (decision 0106), with Link an issue's picker. */
function Reports({ onOpen, onUnlink, onSearch, onChoose }: { readonly onOpen: () => void; readonly onUnlink: () => void; readonly onSearch: (text: string) => void; readonly onChoose: () => void }): ReactNode {
  const ticket: Ticket = { ...open, assignee: SAM, issues: [BUG_142, BUG_151] };
  return (
    <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", gap: "16px", maxInlineSize: "720px" }}>
      <TicketFields
        ticket={ticket}
        onStatus={fn()}
        onPriority={fn()}
        onClaim={fn()}
        issues={{ onOpen, onUnlink, picker: { choices: [BUG_160, BUG_142, BUG_151], linked: ticket.issues.map((i) => i.id), onSearch, onChoose } }}
      />
      <div style={{ display: "flex", gap: "6px" }}>
        <TicketMarks ticket={ticket} />
      </div>
    </div>
  );
}

/** An issue in progress, with the customers waiting on it; a fixed one says to tell the customer,
 * and the list's mark says it is fixed. */
export const WithIssues: StoryObj<typeof Reports> = {
  render: (args) => <Reports {...args} />,
  args: { onOpen: fn(), onUnlink: fn(), onSearch: fn(), onChoose: fn() },
  play: async ({ canvas, args }) => {
    const fields = canvas.getByRole("region", { name: "Ticket" });
    await expect(within(fields).getByText("3 customers waiting")).toBeInTheDocument();
    await expect(within(fields).getByText("Let the customer know")).toBeInTheDocument();
    await expect(canvas.getByText("BUG-151 fixed")).toBeInTheDocument();
    await userEvent.click(within(fields).getByRole("button", { name: "BUG-142" }));
    await expect(args.onOpen).toHaveBeenCalledWith(BUG_142);
    await userEvent.click(within(fields).getByRole("button", { name: "Unlink BUG-151" }));
    await expect(args.onUnlink).toHaveBeenCalledWith(BUG_151);
  },
};

/** Link an issue searches the issues the user can see, without those linked already; choosing one
 * links it and closes the picker. */
export const LinkingAnIssue: StoryObj<typeof Reports> = {
  ...WithIssues,
  parameters: { overlay: true },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Link an issue" }));
    const dialog = within(document.body).getByRole("dialog", { name: "Link an issue" });
    await expect(args.onSearch).toHaveBeenCalledWith("");
    await userEvent.type(within(dialog).getByRole("searchbox", { name: "Find an issue" }), "accents");
    await expect(args.onSearch).toHaveBeenLastCalledWith("accents");
    const choices = within(dialog).getByRole("grid", { name: "Issues" });
    await expect(within(choices).queryByText(/BUG-142/)).toBeNull();
    await userEvent.click(within(choices).getByText("BUG-160 Search misses titles with accents"));
    await expect(args.onChoose).toHaveBeenCalledWith(BUG_160);
    await expect(within(document.body).queryByRole("dialog", { name: "Link an issue" })).toBeNull();
  },
};
