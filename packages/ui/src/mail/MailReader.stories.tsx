import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { contract, diagram, photo, stopped, uploading } from "../attachments/fixtures.ts";
import { withChat } from "../chat/fixtures.tsx";
import { at, conversation, JONAS, MAYA, mine, navigation, readerHandlers, SAM, support, SUPPORT_BOX, text } from "./fixtures.tsx";
import { MailReader } from "./MailReader.tsx";

const on = readerHandlers();

const meta = {
  title: "Mail/Reader",
  component: MailReader,
  decorators: [
    withChat,
    (Story) => (
      <div style={{ blockSize: "640px", display: "grid", gridTemplateColumns: "minmax(0, 1fr)" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
  args: { items: conversation, mailbox: mine, folders: navigation.folders, labels: navigation.labels, on, reply: null },
} satisfies Meta<typeof MailReader>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Asked to approve: the answer goes to Mail, and earlier messages unfold. */
export const Approval: Story = {
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Approve" }));
    await expect(args.on.onDecide).toHaveBeenCalledWith(conversation[2], true);
    await userEvent.click(canvas.getByRole("button", { name: "2 earlier messages" }));
    await expect(canvas.getAllByRole("article")).toHaveLength(3);
    await expect(canvas.getByText("Opened by Maya Chen")).toBeInTheDocument();
  },
};

/** Decided: who approved says so, and the question is gone. */
export const Decided: Story = {
  args: {
    items: conversation.map((i) => (i.approval ? { ...i, read: true, decisions: [{ by: SAM, decision: "approved", pending: false }] } : i)),
  },
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("button", { name: "Approve" })).toBeNull();
    await expect(canvas.getByText("Approved by you")).toBeInTheDocument();
  },
};

/** In a shared inbox, unclaimed, with a reply being written. */
export const Unclaimed: Story = {
  args: {
    items: [{ ...conversation[0]!, to: [support.audience], cc: [], labels: [], body: text("Hello, is there a way to export a whole mailbox?") }],
    mailbox: support,
    reply: { placeholder: "Reply to Maya Chen", draft: text("Not yet: it's coming with the mail gateway."), onDraft: fn(), onSend: fn() },
  },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Claim" }));
    await expect(args.on.onClaim).toHaveBeenCalledWith(true);
  },
};

/** Claimed by the user and done; filed in a folder, so it can go back to the Inbox. */
export const ClaimedAndDone: Story = {
  args: {
    items: [
      {
        ...conversation[0]!,
        to: [support.audience],
        labels: [],
        filed: [{ mailbox: SUPPORT_BOX, folder: "archive" }],
        claims: [{ mailbox: SUPPORT_BOX, by: SAM, done: true, pending: false }],
      },
    ],
    mailbox: support,
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("You marked this done.")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Move to Inbox" })).toBeInTheDocument();
  },
};

/** Sent by a delegate, an automatic reply, and mail Mail refused to send. */
export const Marks: Story = {
  args: {
    items: [
      { ...conversation[0]!, id: "a", from: JONAS, author: JONAS, auto: "away", subject: "Out of office", labels: [], body: text("I'm away until Monday.") },
      { ...conversation[1]!, id: "b", from: SAM, author: MAYA, at: at(9, 50), labels: [], receipts: [], refused: { code: "too-many" } },
    ],
    refusal: () => "too many recipients",
  },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "1 earlier message" }));
    await expect(canvas.getByText("Automatic reply")).toBeInTheDocument();
    await expect(canvas.getByText("sent by Maya Chen")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Discard" }));
    await expect(args.on.onDiscard).toHaveBeenCalled();
  },
};

/** An item's files at its end: images as thumbnails, other files as chips. */
export const WithFiles: Story = {
  args: {
    items: [{ ...conversation[2]!, read: true, body: text("Both versions attached, and the photos from the walk-through."), attachments: [photo, diagram, contract] }],
  },
};

/**
 * Mail held because a file stopped uploading says so; the reply at the foot takes files from
 * Attach, a paste or a drop.
 */
export const ReplyWithFiles: Story = {
  args: {
    items: [{ ...conversation[1]!, read: true, pending: true, attachments: [stopped] }],
    stopped: () => ({ name: "Floor plan.pdf", onRetry: fn() }),
    reply: { placeholder: "Reply to Maya Chen", draft: null, onDraft: fn(), onSend: fn(), attachments: [uploading], onAttach: fn(), onRemoveAttachment: fn() },
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Not sent: “Floor plan.pdf” stopped uploading.")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Send" })).toBeEnabled();
  },
};

/**
 * In a message window of its own: the toolbar is the title bar, leaving room for the window's
 * controls on the Mac, which can drag the window from anywhere it is not a button.
 */
export const InAWindow: Story = {
  args: { titleBar: "controls" },
  parameters: { sizeClasses: ["mac"] },
  play: async ({ canvas }) => {
    const toolbar = canvas.getByRole("toolbar", { name: "Conversation" });
    await expect(toolbar).toHaveAttribute("data-tauri-drag-region");
    await expect(toolbar.querySelector(".cl-mail-window-controls")).not.toBeNull();
  },
};

/**
 * A ticket (decision 0103): its fields stand in place of the claim, and the newest item is the
 * team's internal note, marked as never sent. Reply answers the customer's mail, not the note.
 */
export const TicketWithANote: Story = {
  args: {
    items: [
      { ...conversation[0]!, read: true, to: [support.audience], cc: [], labels: [], body: text("Hello, is there a way to export a whole mailbox?") },
      {
        ...conversation[0]!,
        id: "note",
        author: JONAS,
        from: support.audience,
        to: [support.audience],
        cc: [],
        labels: [],
        receipts: [],
        note: true,
        at: at(10, 5),
        body: text("Not yet: it comes with the mail gateway. I'll answer."),
      },
    ],
    mailbox: support,
    ticket: <div role="region" aria-label="Ticket" />,
  },
  play: async ({ canvas, args }) => {
    await expect(canvas.queryByRole("button", { name: "Claim" })).toBeNull();
    await expect(canvas.getByRole("article", { name: /^Internal note from Jonas Weber/ })).toBeInTheDocument();
    await expect(canvas.getByText("Only the people in support@ see this")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Reply" }));
    await expect(args.on.onReply).toHaveBeenLastCalledWith(expect.objectContaining({ id: conversation[0]!.id }), false);
  },
};
