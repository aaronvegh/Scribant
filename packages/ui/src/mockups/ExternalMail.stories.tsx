/**
 * The Phase 2 mockup of mail from outside (plan step 2, decision 0093; spec 6.8 and 8.3): the
 * gateway's banner and remote images held back, the warning when mail goes inside and outside
 * at once, and quarantine. The whole window from the real shell and Mail, with the gateway's
 * parts as first drafts. Invented people and mail, at Chat's fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ReactNode } from "react";
import { expect, fn, within } from "storybook/test";

import { MAYA, SAM, text } from "../chat/fixtures.tsx";
import { GatewayBanner, QuarantineMark, QuarantineReader, RemoteImages } from "../gateway/Gateway.tsx";
import type { Arrival, Quarantined } from "../gateway/types.ts";
import { mine, navigation, readerHandlers, SAM_BOX, settings, support } from "../mail/fixtures.tsx";
import { MailCompose } from "../mail/MailCompose.tsx";
import { MailLayout } from "../mail/MailLayout.tsx";
import { MailListPane } from "../mail/MailListPane.tsx";
import { MailNav } from "../mail/MailNav.tsx";
import { MailReader } from "../mail/MailReader.tsx";
import type { MailItem, MailRow } from "../mail/types.ts";
import { at, customers, DANA, MARCO, MockWindow, recipients, withPeople } from "./fixtures.tsx";

function row(fields: Partial<MailRow> & Pick<MailRow, "conversation" | "from" | "subject" | "snippet" | "at">): MailRow {
  return {
    item: fields.conversation,
    items: [fields.conversation],
    author: fields.from,
    to: [SAM],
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

const inbox: readonly MailRow[] = [
  row({ conversation: "e1", from: DANA, subject: "Re: Pilot kickoff next Tuesday", snippet: "Thanks for the walkthrough. We'll have four people on Tuesday's call.", at: at(9, 31), unread: true }),
  row({ conversation: "e2", from: MAYA, subject: "Design review agenda", snippet: "Moved to 14:00. Three things to decide: the tabs, the banner, the badge.", at: at(8, 55) }),
  row({ conversation: "e3", from: MARCO, subject: "Kestrel Labs: renewal quote", snippet: "Attached the quote for next year, with the seats we discussed.", at: at(16, 10, -1), attached: true }),
];

const pilot: readonly MailItem[] = [
  {
    id: "e1-1",
    conversation: "e1",
    author: DANA,
    from: DANA,
    to: [SAM],
    cc: [MAYA],
    bcc: [],
    subject: "Re: Pilot kickoff next Tuesday",
    body: text(
      "Hi Sam,",
      "Thanks for the walkthrough. We'll have four people on Tuesday's call: me, two engineers and our IT lead, who will want to talk about running Scribant ourselves.",
      "Could you send the proposal beforehand, along with what self-hosting needs on our side?",
      "Best,\nDana",
    ),
    attachments: [],
    at: at(9, 31),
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
  },
];

const arrival: Arrival = { address: "dana@northwind.example", checks: { spf: "pass", dkim: "pass", dmarc: "pass" }, images: 2 };

const nav = (quarantine: boolean): ReactNode => (
  <MailNav
    navigation={navigation}
    place={{ kind: "mailbox", mailbox: SAM_BOX, folder: { kind: "inbox" } }}
    onSelect={fn()}
    onWrite={fn()}
    onSettings={fn()}
    quarantine={{ count: 3, chosen: quarantine, onSelect: fn() }}
  />
);

/** Sam's Inbox, with mail from a customer open: the gateway's banner over it, images held back. */
function Reading(): ReactNode {
  const view = (
    <MailLayout
      nav={nav(false)}
      list={<MailListPane title="Inbox" rows={inbox} selected={["e1"]} onSelect={fn()} />}
      reader={
        <MailReader
          items={pilot}
          mailbox={mine}
          folders={navigation.folders}
          labels={navigation.labels}
          on={readerHandlers()}
          before={() => (
            <>
              <GatewayBanner arrival={arrival} />
              <RemoteImages domain="northwind.example" onLoad={fn()} onAlways={fn()} />
            </>
          )}
          reply={{ placeholder: "Reply to Dana Whitfield", draft: null, onDraft: fn(), onSend: fn(), onAttach: fn() }}
        />
      }
      reading
    />
  );
  return <MockWindow open="mail" view={{ title: "Inbox", navigator: nav(false), content: view }} />;
}

const held: readonly Quarantined[] = [
  {
    id: "q1",
    name: "Hetzner Billing",
    address: "billing@hetzner-invoices.example",
    subject: "Your invoice for October is overdue",
    at: at(7, 12),
    text: "Dear customer,\n\nYour invoice INV-20931 is overdue. Open the attached file to see the amount and pay today to avoid your servers being switched off.\n\nhttps://hetzner-invoices.example/pay",
    reason: { kind: "forged", domain: "hetzner.com" },
    checks: { spf: "fail", dkim: "none", dmarc: "fail" },
    score: 7.4,
    attachments: ["Invoice-20931.zip"],
  },
  {
    id: "q2",
    name: "Accounts",
    address: "accounts@fernwood-supply.example",
    subject: "Remittance advice",
    at: at(18, 40, -1),
    text: "Please find the remittance advice attached.",
    reason: { kind: "failed" },
    checks: { spf: "none", dkim: "none", dmarc: "none" },
    score: null,
    attachments: ["Remittance.docm"],
  },
  {
    id: "q3",
    name: "Growth Tips",
    address: "hello@growthtips.example",
    subject: "10x your team's output this quarter",
    at: at(11, 2, -2),
    text: "Teams like yours are switching to…",
    reason: { kind: "spam" },
    checks: { spf: "pass", dkim: "pass", dmarc: "none" },
    score: 8.2,
    attachments: [],
  },
];

/** Sam's quarantine: what the gateway held back, and why, with one open. */
function QuarantineView(): ReactNode {
  const rows = held.map((q) => row({ conversation: q.id, from: q.address, author: q.address, subject: q.subject, snippet: q.text.split("\n").find((l) => l.trim() !== "" && !l.startsWith("Dear")) ?? "", at: q.at, attached: q.attachments.length > 0 }));
  const first = held[0];
  const view = (
    <MailLayout
      nav={nav(true)}
      list={
        <MailListPane
          title="Quarantine"
          filters={false}
          rows={rows}
          selected={["q1"]}
          onSelect={fn()}
          marks={(r) => {
            const q = held.find((h) => h.id === r.conversation);
            return q === undefined ? null : <QuarantineMark reason={q.reason} />;
          }}
        />
      }
      reader={first === undefined ? null : <QuarantineReader mail={first} onRelease={fn()} onDelete={fn()} />}
      reading
    />
  );
  return <MockWindow open="mail" view={{ title: "Quarantine", navigator: nav(true), content: view }} />;
}

/** The compose window, with a teammate and a customer in To: the warning sits above the words. */
function Mixed(): ReactNode {
  return (
    <div style={{ blockSize: "100vh" }}>
      <MailCompose
        title="Proposal for the Northwind pilot"
        initial={{
          from: null,
          subject: "Proposal for the Northwind pilot",
          body: text("Hi Dana,", "Here's the proposal for the pilot, with what self-hosting needs on your side. Maya will join us on Tuesday."),
          to: [DANA, MAYA],
          cc: [],
          bcc: [],
          replyTo: null,
          forwarded: null,
          importance: null,
          respondBy: null,
          approval: false,
          attachments: [],
        }}
        sendAt={null}
        mailboxes={[mine, support]}
        candidates={recipients}
        templates={settings.templates}
        onDraft={fn()}
        onSend={fn()}
        onScheduled={fn()}
      />
    </div>
  );
}

const meta = {
  title: "Mockups/External mail",
  decorators: [withPeople],
  // The page's own shell, which iOS never draws (decision 0126): Dynamic Type's 200% is checked
  // in the system shell's stories, which are what iOS shows (decision 0155).
  parameters: { frame: false, largeText: false, sizeClasses: ["mac"], everyMode: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** Mail from a customer: marked Outside, the gateway's banner saying it checked out, and its images held back. */
export const FromOutside: Story = {
  render: () => <Reading />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("From outside your team.")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Load images" })).toBeInTheDocument();
  },
};

/** Writing to a teammate and a customer at once: the customer is amber, and the window warns. */
export const MixedRecipients: Story = {
  render: () => <Mixed />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Some of these people are outside your team.")).toBeInTheDocument();
    await expect(canvas.getByRole("row", { name: `${customers[0]?.name ?? ""}, outside your team` })).toBeInTheDocument();
  },
};

/** Quarantine: each held mail's reason in the list, and one open, its links and files held back. */
export const Quarantine: Story = {
  render: () => <QuarantineView />,
  play: async ({ canvas }) => {
    const reader = canvas.getByRole("region", { name: "Your invoice for October is overdue" });
    await expect(within(reader).getByText("Held in quarantine.")).toBeInTheDocument();
    await expect(within(reader).getByRole("button", { name: "Release to Inbox" })).toBeInTheDocument();
  },
};
