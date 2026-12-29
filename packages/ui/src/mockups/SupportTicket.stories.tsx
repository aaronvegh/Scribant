/**
 * The Phase 2 mockup of a support ticket in Mail (plan step 2, decision 0093): the whole window,
 * from the real shell and Mail, with the ticket's parts as Mail shows them (decision 0103), and the
 * issues it reports (decision 0106). Invented customers and mail, at Chat's fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, within } from "storybook/test";

import { JONAS, SAM, text } from "../chat/fixtures.tsx";
import { navigation, readerHandlers, support, SUPPORT, SUPPORT_BOX } from "../mail/fixtures.tsx";
import { MailLayout } from "../mail/MailLayout.tsx";
import { MailListPane } from "../mail/MailListPane.tsx";
import { MailNav } from "../mail/MailNav.tsx";
import { MailReader } from "../mail/MailReader.tsx";
import type { MailItem, MailRow } from "../mail/types.ts";
import { ReplyKindSwitch, TicketFields, TicketMarks, TicketViewPicker, useReplyPlaceholder, type ReplyKind } from "../support/Ticket.tsx";
import type { Ticket, TicketView } from "../support/types.ts";
import type { Device } from "../shell/types.ts";
import { at, DANA, INES, layoutOf, MARCO, MockWindow, sized, TOM, usePhoneScreens, withPeople, type PhoneScreen } from "./fixtures.tsx";

const BUG_142 = { id: "i142", key: "BUG-142", title: "Sync stalls after the Mac wakes", status: "progress", waiting: 3 };
const BUG_151 = { id: "i151", key: "BUG-151", title: "PDF export drops tables", status: "fixed", waiting: 1 };

const tickets: Readonly<Record<string, Ticket>> = {
  t1: { number: 318, prefix: "SUPPORT", status: "open", priority: "high", assignee: SAM, issues: [BUG_142] },
  t2: { number: 321, prefix: "SUPPORT", status: "new", priority: "urgent", assignee: null, issues: [] },
  t3: { number: 309, prefix: "SUPPORT", status: "waiting", priority: "normal", assignee: SAM, issues: [] },
  t4: { number: 301, prefix: "SUPPORT", status: "waiting", priority: "normal", assignee: JONAS, issues: [BUG_151] },
};

function row(fields: Partial<MailRow> & Pick<MailRow, "conversation" | "from" | "subject" | "snippet" | "at">): MailRow {
  return {
    item: fields.conversation,
    items: [fields.conversation],
    author: fields.from,
    to: [SUPPORT],
    count: 1,
    unread: false,
    starred: false,
    importance: null,
    respondBy: null,
    waitingOnMe: null,
    waitingOnOthers: null,
    awaitingDecision: false,
    claim: null,
    labels: [],
    attached: false,
    pending: false,
    refused: null,
    ...fields,
  };
}

const rows: readonly MailRow[] = [
  row({ conversation: "t1", from: DANA, subject: "Sync stops after the Mac sleeps", snippet: "Since Tuesday's update, the app stays on “Connecting…” after my Mac wakes.", at: at(9, 31), count: 3 }),
  row({ conversation: "t2", from: MARCO, subject: "Can't attach files over 2 GB", snippet: "The upload gets to 99% and then starts again from zero.", at: at(16, 40, -1), unread: true }),
  row({ conversation: "t3", from: INES, subject: "Invoice address needs changing", snippet: "Our billing address moved in October. Could you update it?", at: at(11, 5, -1) }),
  row({ conversation: "t4", from: TOM, subject: "Export to PDF loses tables", snippet: "When I export the release notes, the tables come out as plain text.", at: at(15, 20, -2), count: 4 }),
];

function item(fields: Partial<MailItem> & Pick<MailItem, "id" | "from" | "to" | "at" | "body">): MailItem {
  return {
    conversation: "t1",
    author: fields.from,
    cc: [],
    bcc: [],
    subject: "Sync stops after the Mac sleeps",
    attachments: [],
    replyTo: null,
    forwarded: null,
    auto: null,
    importance: null,
    respondBy: null,
    approval: false,
    decisions: [],
    claims: [],
    read: false,
    starred: false,
    labels: [],
    filed: [],
    receipts: [],
    pending: false,
    refused: null,
    ...fields,
  };
}

const conversation: readonly MailItem[] = [
  item({
    id: "t1-1",
    from: DANA,
    to: [SUPPORT],
    at: at(14, 2, -1),
    body: text(
      "Hi, since Tuesday's update the app stays on “Connecting…” after my Mac wakes from sleep, and new messages don't appear until I quit and open it again.",
      "Two of my colleagues see the same thing.",
    ),
  }),
  item({
    id: "t1-n",
    from: SUPPORT,
    author: JONAS,
    to: [SUPPORT],
    at: at(15, 40, -1),
    note: true,
    body: text("Same as BUG-142: the connection isn't opened again after wake. The fix is in review. I've linked the ticket, so Dana hears when it ships."),
  }),
  item({
    id: "t1-2",
    from: SUPPORT,
    author: SAM,
    to: [DANA],
    at: at(16, 5, -1),
    body: text(
      "Thanks, Dana. We've reproduced it, and a fix is on its way. Until then, quitting and opening Scribant again after sleep brings your messages back.",
      "I'll write again as soon as the update is out.",
    ),
  }),
];

const counts: Readonly<Record<TicketView, number>> = { all: 53, mine: 2, new: 1, open: 6, waiting: 5, solved: 41 };

/** The window: the shell, with Mail open on the support mailbox and a ticket chosen. */
function Window({ device = "mac", platform, start = "chosen" }: { readonly device?: Device; readonly platform?: Device; readonly start?: PhoneScreen }): ReactNode {
  const screens = usePhoneScreens(device, start, "Mail", "support@", { ownBack: true, placesTitled: true });
  const [chosen, setChosen] = useState("t1");
  const [ticket, setTicket] = useState<Ticket>(tickets["t1"] ?? { number: 0, prefix: "SUPPORT", status: "new", priority: "normal", assignee: null, issues: [] });
  const [view, setView] = useState<TicketView>("mine");
  const [kind, setKind] = useState<ReplyKind>("reply");
  const placeholder = useReplyPlaceholder(kind);
  const nav = <MailNav navigation={navigation} place={{ kind: "mailbox", mailbox: SUPPORT_BOX, folder: { kind: "inbox" } }} onSelect={screens.toList} onWrite={fn()} onSettings={fn()} />;
  const mail = (
    <MailLayout
      nav={nav}
      list={
        <MailListPane
          title="support@"
          rows={rows}
          selected={[chosen]}
          onSelect={(picked) => {
            setChosen(picked[0]?.conversation ?? chosen);
            screens.toChosen();
          }}
          picker={<TicketViewPicker view={view} onView={setView} counts={counts} />}
          marks={(r) => {
            const shown = r.conversation === "t1" ? ticket : tickets[r.conversation];
            return shown === undefined ? null : <TicketMarks ticket={shown} />;
          }}
        />
      }
      reader={
        <MailReader
          items={conversation}
          mailbox={support}
          folders={navigation.folders}
          labels={navigation.labels}
          on={{ ...readerHandlers(), onBack: screens.phone.onList }}
          ticket={
            <TicketFields
              ticket={ticket}
              onStatus={(status) => setTicket((now) => ({ ...now, status }))}
              onPriority={(priority) => setTicket((now) => ({ ...now, priority }))}
              onClaim={(on) => setTicket((now) => ({ ...now, assignee: on ? SAM : null }))}
              issues={{
                onOpen: fn(),
                onUnlink: (issue) => setTicket((now) => ({ ...now, issues: now.issues.filter((i) => i.id !== issue.id) })),
                picker: {
                  choices: [BUG_142, BUG_151],
                  linked: ticket.issues.map((i) => i.id),
                  onSearch: fn(),
                  onChoose: (issue) => setTicket((now) => ({ ...now, issues: [...now.issues, issue] })),
                },
              }}
            />
          }
          reply={{
            placeholder,
            draft: null,
            onDraft: fn(),
            onSend: fn(),
            onAttach: fn(),
            note: kind === "note",
            above: <ReplyKindSwitch kind={kind} onKind={setKind} customer="dana@northwind.example" mailbox="support@" />,
          }}
        />
      }
      reading={screens.reading}
      phone={screens.phone}
    />
  );
  return <MockWindow device={device} {...(platform === undefined ? {} : { platform })} open="mail" view={{ title: "support@", navigator: nav, ownBar: true, content: mail }} />;
}

const meta = {
  title: "Mockups/Support ticket",
  component: Window,
  decorators: [withPeople],
  // The page's own shell, which iOS never draws (decision 0126): Dynamic Type's 200% is checked
  // in the system shell's stories, which are what iOS shows (decision 0155).
  parameters: { frame: false, largeText: false, sizeClasses: ["mac"], everyMode: true },
} satisfies Meta<typeof Window>;

export default meta;
type Story = StoryObj<typeof meta>;

/**
 * A ticket assigned to Sam: its fields over the conversation, the customer's mail marked
 * Outside, a teammate's internal note between the mail, and the reply box set to reply.
 */
export const AssignedToMe: Story = {
  play: async ({ canvas }) => {
    const fields = canvas.getByRole("region", { name: "Ticket" });
    await expect(within(fields).getByRole("button", { name: "BUG-142" })).toBeInTheDocument();
    await expect(canvas.getByRole("article", { name: /^Internal note from Jonas Weber/ })).toBeInTheDocument();
    await expect(canvas.getByText("To dana@northwind.example · goes outside your team, from support@")).toBeInTheDocument();
  },
};

/** The reply box switched to a note: it says the note is seen only by the mailbox's people. */
export const WritingANote: Story = {
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("radio", { name: "Internal note" }));
    await expect(canvas.getByText("Seen only by the people in support@; never sent")).toBeInTheDocument();
  },
};
