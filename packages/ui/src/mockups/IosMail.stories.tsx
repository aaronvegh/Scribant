/**
 * Mail on iOS, as the touch idiom draws it (decision 0132), after Chat's approved mockups: the
 * mailboxes, a mailbox's list, a conversation, a mail being written in the system's sheet
 * (decision 0129), and a support ticket with its fields and a note (decision 0103). The page is
 * the real shell inside the system's, with Mail's real parts in their touch forms; the bars round
 * it are a stand-in for the system's (`system-frame/fixtures.tsx`). Invented people and mail, at
 * Chat's fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useMemo, useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor } from "storybook/test";

import { at, conversation, candidates, JONAS, MAYA, mine, navigation, readerHandlers, rows, SAM_BOX, support, SUPPORT_BOX, supportRows } from "../mail/fixtures.tsx";
import { MailCompose } from "../mail/MailCompose.tsx";
import { MailListPane } from "../mail/MailListPane.tsx";
import { MailNav } from "../mail/MailNav.tsx";
import { MailReader } from "../mail/MailReader.tsx";
import type { MailItem, MailPlace } from "../mail/types.ts";
import { text } from "../chat/fixtures.tsx";
import { renderSampleApp, sampleSwitcher } from "../shell/fixtures.tsx";
import { Shell, useShellState, type AppLevel, type AppView } from "../shell/Shell.tsx";
import type { SystemChrome } from "../shell/system.ts";
import type { Device, ShellApp } from "../shell/types.ts";
import { ReplyKindSwitch, TicketFields, TicketMarks, TicketViewPicker } from "../support/Ticket.tsx";
import type { Ticket, TicketView } from "../support/types.ts";
import { SystemFrame, SystemSheet, useStandIn, type FrameArrangement, type FrameBars } from "../system-frame/fixtures.tsx";
import { apps, unread, withPeople } from "./fixtures.tsx";

const pinned = apps.map((app) => app.id);

/**
 * What the Mac's toolbar and its "…" hold, under touch in the system's bar: Archive and Delete as
 * items, which the contract carries since decision 0146 (`items` below), and the rest in the bar's "…" menu,
 * which it carries now (decision 0130). Reply is the box at the foot of the conversation.
 */
const conversationMenu = [
  { id: "reply-all", title: "Reply All", run: fn() },
  { id: "forward", title: "Forward", run: fn() },
  { id: "star", title: "Star", run: fn() },
  { id: "unread", title: "Mark as Unread", run: fn() },
  { id: "move", title: "Move to…", run: fn() },
  { id: "label", title: "Label…", run: fn() },
  { id: "discuss", title: "Discuss in Chat", run: fn() },
];
const conversationItems = [
  { id: "archive", title: "Archive" },
  { id: "delete", title: "Delete" },
];

type Place = "mailboxes" | "list" | "conversation";
/** Sam's own Inbox, or the support mailbox's tickets. */
type Box = "inbox" | "support";

const inbox: MailPlace = { kind: "mailbox", mailbox: SAM_BOX, folder: { kind: "inbox" } };
const supportInbox: MailPlace = { kind: "mailbox", mailbox: SUPPORT_BOX, folder: { kind: "inbox" } };

const ticket: Ticket = { number: 318, prefix: "SUPPORT", status: "open", priority: "high", assignee: null, issues: [{ id: "i142", key: "BUG-142", title: "Sync stalls after the Mac wakes", status: "progress", waiting: 3 }] };
const ticketCounts: Readonly<Record<TicketView, number>> = { all: 53, mine: 2, new: 1, open: 6, waiting: 5, solved: 41 };

/** The support mailbox's Export conversation as a ticket: the customer's mail, then a note between the team. */
const ticketItems: readonly MailItem[] = (conversation.slice(0, 1) as readonly MailItem[]).flatMap((first): MailItem[] => {
  const asked: MailItem = { ...first, id: "s2-1", conversation: "s2", from: MAYA, author: MAYA, to: [support.audience], cc: [], subject: "Export of last year's mail", labels: [], importance: null, respondBy: null, approval: false, decisions: [], read: true, body: text("Is there a way to export a whole mailbox? Our auditors want last year's mail as files.") };
  return [asked, { ...asked, id: "s2-n", from: support.audience, author: JONAS, to: [support.audience], at: at(10, 40), note: true, body: text("Export is on the roadmap for Q1. Until then, I can send them the mailbox from the server.") }];
});

interface ScreenProps {
  readonly bars: FrameBars;
  /** One column, or the list beside or over what is chosen (decisions 0128 and 0131). */
  readonly arrangement?: FrameArrangement;
  readonly at: Place;
  readonly box?: Box;
  /** Over what is chosen, the list out over it, as by the sidebar button. */
  readonly listOut?: boolean;
  /** What the device is, as iOS's shell names it: the iPad, or an iPhone (the Duo is one). */
  readonly device?: Device;
}

/**
 * Mail's levels, as the app gives them to the shell (`MailApp.tsx`): the mailboxes, a mailbox's
 * list, then a conversation. In two columns the two pages read the one state.
 */
function mailView(place: Place, box: Box, go: (place: Place) => void): AppView {
  const tickets = box === "support";
  const nav = <MailNav navigation={navigation} place={tickets ? supportInbox : inbox} onSelect={() => go("list")} onWrite={fn()} onSettings={fn()} />;
  const list = tickets ? (
    <MailListPane
      title="support@"
      rows={supportRows}
      selected={place === "conversation" ? ["s2"] : []}
      onSelect={() => go("conversation")}
      picker={<TicketViewPicker view="all" onView={fn()} counts={ticketCounts} />}
      marks={(r) => (r.conversation === "s2" ? <TicketMarks ticket={ticket} /> : null)}
    />
  ) : (
    <MailListPane title="Inbox" rows={rows} selected={place === "conversation" ? ["m1"] : []} onSelect={() => go("conversation")} />
  );
  const reader = tickets ? (
    <MailReader
      items={ticketItems}
      mailbox={support}
      folders={navigation.folders}
      labels={navigation.labels}
      on={readerHandlers()}
      toolbar={false}
      ticket={<TicketFields ticket={ticket} onStatus={fn()} onPriority={fn()} onClaim={fn()} />}
      reply={{ placeholder: "Reply to the customer", draft: null, onDraft: fn(), onSend: fn(), onAttach: fn(), above: <ReplyKindSwitch kind="reply" onKind={fn()} customer="dana@northwind.example" mailbox="support@" /> }}
    />
  ) : (
    <MailReader
      items={conversation}
      mailbox={mine}
      folders={navigation.folders}
      labels={navigation.labels}
      on={readerHandlers()}
      toolbar={false}
      reply={{ placeholder: "Reply to Maya Chen", draft: null, onDraft: fn(), onSend: fn(), onAttach: fn() }}
    />
  );
  const title = tickets ? "support@" : "Inbox";
  const levels: AppLevel[] = [{ id: "places", title: "Mailboxes", content: nav }];
  if (place !== "mailboxes") levels.push({ id: `list.${box}`, title, content: list });
  if (place === "conversation") levels.push({ id: `item.${box}`, title: tickets ? "Export of last year's mail" : "Contract renewal: two clauses to settle", content: reader, task: true, menu: conversationMenu });
  return {
    title,
    content: place === "mailboxes" ? nav : place === "list" ? list : reader,
    levels: {
      levels,
      back: (depth, keepsChosen) => {
        if (depth < 2) go("mailboxes");
        else if (!keepsChosen) go("list");
      },
      location: place,
      go: (to) => go(to === "conversation" ? "conversation" : to === "mailboxes" ? "mailboxes" : "list"),
      nothing: "Choose a conversation.",
      create: { title: "New Message", kind: "compose", run: fn() },
    },
  };
}

/** One page of the app: the main one, or in two columns the detail column's. */
function Page({ chrome, role, columns, device, mail }: { readonly chrome: SystemChrome; readonly role: "main" | "detail"; readonly columns: 1 | 2; readonly device: Device; readonly mail: AppView }): ReactNode {
  const [state, dispatch] = useShellState(pinned, ["mail"]);
  const system = useMemo(() => ({ chrome, counts: unread, columns, role }), [chrome, columns, role]);
  const renderApp = (app: ShellApp): AppView => (app.id === "mail" ? mail : renderSampleApp(app));
  return <Shell apps={apps} state={state} onAction={dispatch} switcher={{ ...sampleSwitcher, onSwitch: fn(), onAdd: fn(), onRemove: fn() }} device={device} system={system} onAsk={fn()} renderApp={renderApp} />;
}

function Screen({ bars, arrangement = "one", at, box = "inbox", listOut = false, device = "iphone" }: ScreenProps): ReactNode {
  const standIn = useStandIn();
  const detailStandIn = useStandIn();
  const [place, setPlace] = useState<Place>(at);
  const mail = mailView(place, box, setPlace);
  const two = arrangement !== "one";
  return (
    <SystemFrame
      standIn={standIn}
      bars={bars}
      arrangement={arrangement}
      listOut={listOut}
      apps={apps}
      items={{ "mail:item.inbox": conversationItems, "mail:item.support": conversationItems }}
      {...(two ? { detail: <Page chrome={detailStandIn.chrome} role="detail" columns={2} device={device} mail={mail} /> } : {})}
    >
      <Page chrome={standIn.chrome} role="main" columns={two ? 2 : 1} device={device} mail={mail} />
    </SystemFrame>
  );
}

const meta = {
  title: "Mockups/iOS Mail",
  component: Screen,
  decorators: [withPeople],
  parameters: { frame: false, sizeClasses: ["iphone"], playSize: "iphone", everyMode: true },
  args: { bars: "bottom", at: "list" },
} satisfies Meta<typeof Screen>;

export default meta;

/** Two columns are two pages, each a web view of its own in the app (decision 0128). */
const twoPages = {
  pagesInOne: true,
  a11y: { config: { rules: [{ id: "landmark-no-duplicate-main", enabled: false }, { id: "landmark-unique", enabled: false }] } },
} as const;
type Story = StoryObj<typeof meta>;

/**
 * Mail's first screen, as Apple's Mail has it: the mailboxes, each with its lists, as iOS's
 * list under headings in the theme's own type; New Message is the compose item of the system's bar.
 */
export const Mailboxes: Story = {
  args: { at: "mailboxes" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("listbox", { name: "Mailboxes" })).toBeVisible();
  },
};

/**
 * The Inbox: the search field and the filters as iOS draws them, and the conversations from edge
 * to edge at the layout margin, with a line between them from where the words start.
 */
export const Inbox: Story = {
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("grid", { name: "Conversations in Inbox" })).toBeVisible();
    await expect(canvas.getByRole("radio", { name: "Unread 2" })).toBeVisible();
  },
};

/** Choosing a conversation pushes it over the list, and the system's back button returns. */
export const OpeningAndBack: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.click(await canvas.findByText("Contract renewal: two clauses to settle"));
    await expect(await canvas.findByRole("heading", { name: "Contract renewal: two clauses to settle" })).toBeVisible();
    await userEvent.click(await canvas.findByRole("button", { name: "Back to Inbox" }));
    await waitFor(() => expect(canvas.queryByRole("heading", { name: "Contract renewal: two clauses to settle" })).toBeNull());
  },
};

/** A conversation: its subject in the system's bar, the mail at the layout margin in iOS's reading size, and the reply under it. */
export const Conversation: Story = {
  args: { at: "conversation" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Contract renewal: two clauses to settle" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Approve" })).toBeVisible();
  },
};

/**
 * Writing a mail, in a sheet of the system's (decision 0129): Cancel leaves it, asking about the
 * draft; the sheet's bar shows "New Message" until there is a subject.
 */
export const Writing: Story = {
  // The sheet's page is a document of its own in the app (decision 0129), whose toolbar is a
  // banner at its top level; here it is inside the stand-in's region.
  parameters: { a11y: { config: { rules: [{ id: "landmark-banner-is-top-level", enabled: false }] } } },
  render: () => (
    <SystemSheet title="New Message" cancel="Cancel" under>
      <MailCompose title="New Message" titled={false} windowControls={false} initial={{ from: null, subject: "", body: null, to: [], cc: [], bcc: [], replyTo: null, forwarded: null, importance: null, respondBy: null, approval: false, attachments: [] }} sendAt={null} onAttach={() => Promise.resolve([])} mailboxes={[mine, support]} candidates={candidates} templates={[]} onDraft={fn()} onSend={fn()} onScheduled={fn()} />
    </SystemSheet>
  ),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("button", { name: "Send" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Cancel" })).toBeVisible();
  },
};

/** The support mailbox's tickets: which ones under the filters, and each row's status and priority. */
export const Tickets: Story = {
  args: { box: "support" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("grid", { name: "Conversations in support@" })).toBeVisible();
  },
};

/** A ticket: its fields over the conversation, a note between the team, and the switch between a reply and a note. */
export const ATicket: Story = {
  args: { box: "support", at: "conversation" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Export of last year's mail" })).toBeVisible();
    await expect(canvas.getByRole("radio", { name: "Internal note" })).toBeInTheDocument();
  },
};

/** The iPhone Duo closed: the system's bars down the trailing side. */
export const DuoClosedInbox: Story = {
  args: { bars: "side" },
  parameters: { sizeClasses: ["duo-closed"], playSize: "duo-closed" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("grid", { name: "Conversations in Inbox" })).toBeVisible();
  },
};

/** The Duo upright: the conversation at the whole width, with the list away (decision 0131). */
export const DuoOpen: Story = {
  args: { arrangement: "over", at: "conversation" },
  parameters: { ...twoPages, sizeClasses: ["duo-open"], playSize: "duo-open" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Contract renewal: two clauses to settle" })).toBeVisible();
  },
};

/** The Duo opened like a book: the list as a panel of its own beside the conversation. */
export const DuoSideways: Story = {
  args: { bars: "side", arrangement: "beside", at: "conversation" },
  parameters: { ...twoPages, sizeClasses: ["duo-sideways"], playSize: "duo-sideways" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("grid", { name: "Conversations in Inbox" })).toBeVisible();
    await expect(await canvas.findByRole("heading", { name: "Contract renewal: two clauses to settle" })).toBeVisible();
  },
};

/** The iPad on its side: a ticket beside the tickets, with the tab bar at the top. */
export const IPadLandscape: Story = {
  args: { bars: "top", arrangement: "beside", at: "conversation", box: "support", device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad-landscape"], playSize: "ipad-landscape" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Export of last year's mail" })).toBeVisible();
  },
};

/** The iPad upright: the conversation at the whole width and the list away. */
export const IPad: Story = {
  args: { bars: "top", arrangement: "over", at: "conversation", device: "ipad" },
  parameters: { ...twoPages, sizeClasses: ["ipad"], playSize: "ipad" },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("heading", { name: "Contract renewal: two clauses to settle" })).toBeVisible();
  },
};
