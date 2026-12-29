import type { Meta, StoryObj } from "@storybook/react-vite";
import { Mail } from "lucide-react";
import { expect, fn, userEvent, within } from "storybook/test";

import { Column } from "../shell/Column.tsx";
import { JONAS, SAM, withChat } from "../chat/fixtures.tsx";
import { conversation, navigation, readerHandlers, rows, SAM_BOX, SUPPORT_BOX, supportRows, support } from "./fixtures.tsx";
import { MailLayout, MailPlaceholder } from "./MailLayout.tsx";
import type { MailListActions } from "./MailListMenu.tsx";
import { MailDraftPreview } from "./MailDraftPreview.tsx";
import { DraftListPane, MailListPane } from "./MailListPane.tsx";
import { MailNav } from "./MailNav.tsx";
import { MailReader } from "./MailReader.tsx";

const mail = { id: "mail", name: "Mail", icon: Mail, color: "blue" } as const;
const inbox = { kind: "mailbox", mailbox: SAM_BOX, folder: { kind: "inbox" } } as const;
const nav = <MailNav navigation={navigation} place={inbox} onSelect={fn()} onWrite={fn()} onSettings={fn()} />;
const reader = (
  <MailReader
    items={conversation}
    mailbox={navigation.mailboxes[0] ?? null}
    folders={navigation.folders}
    labels={navigation.labels}
    on={readerHandlers()}
    reply={{ placeholder: "Reply to Maya Chen", draft: null, onDraft: fn(), onSend: fn() }}
  />
);

const meta = {
  title: "Mail/Screen",
  component: MailLayout,
  decorators: [
    withChat,
    (Story, { parameters }) => (
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", blockSize: typeof parameters["windowHeight"] === "string" ? parameters["windowHeight"] : "100vh", padding: "12px", boxSizing: "border-box" }}>
        <Column app={mail} title="Inbox" navigator={nav} focused split={false} onFocus={fn()} onClose={fn()}>
          <Story />
        </Column>
      </div>
    ),
  ],
  parameters: { frame: false },
  args: {
    nav,
    list: <MailListPane title="Inbox" rows={rows} selected={["m1"]} onSelect={fn()} more onMore={fn()} />,
    reader,
    reading: true,
  },
} satisfies Meta<typeof MailLayout>;

export default meta;
type Story = StoryObj<typeof meta>;

/** As in `focus-mail.png`: the mailboxes, the Inbox, and a conversation asking for approval. Narrow, the conversation alone. */
export const Focus: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "Contract renewal: two clauses to settle" })).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Approve" })).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Discuss in Chat" })).toBeInTheDocument();
  },
};

/** No conversation open: in a narrow column, the list. */
export const List: Story = {
  args: { reader: <MailPlaceholder>Choose a conversation.</MailPlaceholder>, reading: false, list: <MailListPane title="Inbox" rows={rows} selected={[]} onSelect={fn()} /> },
  play: async ({ canvas }) => {
    const list = canvas.getByRole("grid", { name: "Conversations in Inbox" });
    await expect(within(list).getAllByRole("row")).toHaveLength(5);
    // Unread, then needing a reply, then a search.
    await userEvent.click(canvas.getByRole("radio", { name: "Unread 2" }));
    await expect(within(list).getAllByRole("row")).toHaveLength(2);
    await userEvent.click(canvas.getByRole("radio", { name: "Needs reply 2" }));
    await expect(within(list).getAllByRole("row")).toHaveLength(2);
    await userEvent.click(canvas.getByRole("radio", { name: "All" }));
    await userEvent.type(canvas.getByRole("searchbox", { name: "Search this list" }), "invoice");
    await expect(within(list).getAllByRole("row")).toHaveLength(1);
  },
};

/** A shared inbox: its other lists are chosen above it, and a conversation says who claimed it. */
export const SharedInbox: Story = {
  args: {
    nav: <MailNav navigation={navigation} place={{ kind: "mailbox", mailbox: SUPPORT_BOX, folder: { kind: "inbox" } }} onSelect={fn()} onWrite={fn()} onSettings={fn()} />,
    list: <MailListPane title="support@" rows={supportRows} selected={["s2"]} onSelect={fn()} folder={{ kind: "inbox" }} onFolder={fn()} />,
    reader: (
      <MailReader
        items={conversation.slice(0, 1).map((first) => ({ ...first, id: "s2", conversation: "s2", subject: "Export of last year's mail", labels: [], to: [support.audience], claims: [{ mailbox: SUPPORT_BOX, by: JONAS, done: false, pending: false }] }))}
        mailbox={support}
        folders={navigation.folders}
        labels={navigation.labels}
        on={readerHandlers()}
        reply={null}
      />
    ),
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Claimed by Jonas Weber", { selector: ".cl-mail-claim-text" })).toBeInTheDocument();
  },
};

const drafts = [
  {
    id: "d1",
    mail: {
      from: null,
      subject: "Offsite agenda",
      body: { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "Morning: the roadmap. Afternoon: hiring, then dinner by the water." }] }] },
      to: ["0196a1e0-0000-7000-8000-000000000004"],
      cc: [],
      bcc: [],
      replyTo: null,
      forwarded: null,
      importance: null,
      respondBy: null,
      approval: false,
      attachments: [],
    },
    files: [],
    sendAt: null,
    savedAt: new Date(2026, 10, 18, 12, 40).toISOString(),
    pending: false,
  },
  { id: "d2", mail: { from: null, subject: "Monday plan", body: null, to: ["0196a1e0-0000-7000-8000-000000000002"], cc: [], bcc: [], replyTo: null, forwarded: null, importance: null, respondBy: null, approval: false, attachments: [] }, files: [], sendAt: new Date(2026, 10, 23, 9, 0).toISOString(), savedAt: new Date(2026, 10, 17, 18, 5).toISOString(), pending: false },
] as const;
const draftChosen = fn();
const draftOpened = fn();
const draftsDeleted = fn();
const draftEdited = fn();

/**
 * The drafts, one of them scheduled, the other chosen and shown as Mac mail shows a draft: Edit,
 * a double-click or Return opens it to write.
 */
export const Drafts: Story = {
  args: {
    nav: <MailNav navigation={navigation} place={{ kind: "drafts" }} onSelect={fn()} onWrite={fn()} onSettings={fn()} />,
    list: <DraftListPane drafts={drafts} selected={["d1"]} onSelect={draftChosen} onOpen={draftOpened} onDelete={draftsDeleted} />,
    reader: <MailDraftPreview draft={drafts[0]} onEdit={draftEdited} onBack={fn()} />,
    reading: true,
  },
  beforeEach: () => {
    for (const f of [draftChosen, draftOpened, draftEdited, draftsDeleted]) f.mockClear();
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText(/Sends/)).toBeInTheDocument();
    const reader = canvas.getByRole("region", { name: "Offsite agenda" });
    await expect(within(reader).getByText("Morning: the roadmap. Afternoon: hiring, then dinner by the water.")).toBeInTheDocument();
    await userEvent.click(within(reader).getByRole("button", { name: "Edit" }));
    await expect(draftEdited).toHaveBeenCalledOnce();
    const list = canvas.getByRole("grid", { name: "Drafts" });
    await userEvent.click(within(list).getByText("Monday plan"));
    await expect(draftChosen).toHaveBeenLastCalledWith([expect.objectContaining({ id: "d2" })]);
    // A right-click offers Edit and Delete; a draft is in no Trash, so Delete asks first, and
    // the next draft is then chosen.
    await userEvent.pointer({ keys: "[MouseRight]", target: within(list).getByText("Offsite agenda") });
    const menu = await within(document.body).findByRole("menu", { name: "Actions for this draft" });
    await expect(within(menu).getByRole("menuitem", { name: "Edit" })).toBeInTheDocument();
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Delete" }));
    const asked = await within(document.body).findByRole("alertdialog", { name: "Delete this draft?" });
    await expect(draftsDeleted).not.toHaveBeenCalled();
    await userEvent.click(within(asked).getByRole("button", { name: "Delete" }));
    await expect(draftsDeleted).toHaveBeenLastCalledWith([expect.objectContaining({ id: "d1" })]);
    await expect(draftChosen).toHaveBeenLastCalledWith([expect.objectContaining({ id: "d2" })]);
    await userEvent.dblClick(within(list).getByText("Offsite agenda"));
    await expect(draftOpened).toHaveBeenLastCalledWith(expect.objectContaining({ id: "d1" }));
  },
};

/** Sent: rows name who mail went to, and the last filter is what others have yet to answer. */
export const Sent: Story = {
  args: {
    nav: <MailNav navigation={navigation} place={{ kind: "mailbox", mailbox: SAM_BOX, folder: { kind: "sent" } }} onSelect={fn()} onWrite={fn()} onSettings={fn()} />,
    list: (
      <MailListPane
        title="Sent"
        sent
        rows={rows.slice(1, 4).map((r, i) => ({ ...r, from: SAM, author: SAM, to: [r.from], unread: false, waitingOnMe: null, waitingOnOthers: i === 0 ? r.respondBy : null }))}
        selected={[]}
        onSelect={fn()}
      />
    ),
    reader: <MailPlaceholder>Choose a conversation.</MailPlaceholder>,
    reading: false,
  },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("radio", { name: "Waiting on others 1" }));
    await expect(within(canvas.getByRole("grid", { name: "Conversations in Sent" })).getAllByRole("row")).toHaveLength(1);
  },
};

/**
 * A window too short for the lists: they scroll inside, and the column itself never does, so
 * no gap opens under the screen.
 */
export const ShortWindow: Story = {
  parameters: { windowHeight: "360px" },
  play: async ({ canvasElement }) => {
    const body = canvasElement.querySelector(".cl-column-body");
    await expect(body).not.toBeNull();
    if (body !== null) await expect(body.scrollHeight).toBeLessThanOrEqual(body.clientHeight);
  },
};

const dropped = fn();
const listActions = { onReply: fn(), onForward: fn(), onRead: fn(), onStar: fn(), onMove: fn(), onLabel: fn(), onDelete: fn() } satisfies MailListActions;

/** The middle of an element, where the pointer goes. */
function middle(element: Element): { clientX: number; clientY: number } {
  const box = element.getBoundingClientRect();
  return { clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 };
}

/** A pointer event from the mouse, or from a finger, as WebKit sends it. */
function pointer(target: EventTarget, type: string, at: { clientX: number; clientY: number }, pointerType = "mouse"): void {
  target.dispatchEvent(new PointerEvent(type, { ...at, bubbles: true, cancelable: true, composed: true, pointerId: 1, pointerType, isPrimary: true, button: 0, buttons: type === "pointerup" ? 0 : 1 }));
}

/** Drags from one element over another, in steps, leaving the button down. */
async function dragOver(from: Element, to: Element): Promise<void> {
  const start = middle(from);
  const end = middle(to);
  pointer(from, "pointerdown", start);
  for (let step = 1; step <= 5; step += 1) {
    const at = { clientX: start.clientX + ((end.clientX - start.clientX) * step) / 5, clientY: start.clientY + ((end.clientY - start.clientY) * step) / 5 };
    pointer(document.elementFromPoint(at.clientX, at.clientY) ?? document.body, "pointermove", at);
    await new Promise((resolve) => requestAnimationFrame(resolve));
  }
}

/**
 * Conversations dragged onto one of the mailbox's lists (decision 0080): the chosen ones go
 * together, a list that takes them is marked while they are over it, and one that does not,
 * such as Sent, is not. The screenshot is taken mid-drag, over Receipts.
 */
export const DraggingToAList: Story = {
  args: {
    nav: <MailNav navigation={navigation} place={inbox} onSelect={fn()} onWrite={fn()} onSettings={fn()} onDrop={dropped} />,
    list: <MailListPane title="Inbox" rows={rows} selected={["m2", "m3"]} onSelect={fn()} actions={listActions} folders={navigation.folders} labels={navigation.labels} draggable />,
    reader: <MailPlaceholder>Choose a conversation.</MailPlaceholder>,
    reading: false,
  },
  parameters: { overlay: true, sizeClasses: ["mac"] },
  beforeEach: () => {
    dropped.mockClear();
  },
  play: async ({ canvas }) => {
    const nav = canvas.getByRole("listbox", { name: "Mailboxes" });
    const navRow = (name: string): HTMLElement => within(nav).getByRole("option", { name });
    const listRow = (subject: string): HTMLElement => canvas.getByText(subject);

    // Over Sent: not marked, and a drop there does nothing.
    await dragOver(listRow("Q4 roadmap review"), navRow("Sent"));
    await expect(navRow("Sent")).not.toHaveAttribute("data-drop-on");
    pointer(window, "pointerup", middle(navRow("Sent")));
    await expect(dropped).not.toHaveBeenCalled();

    // Onto Archive: both chosen conversations go.
    await dragOver(listRow("Offsite: travel and rooms"), navRow("Archive"));
    await expect(navRow("Archive")).toHaveAttribute("data-drop-on");
    await expect(within(document.body).getByText("2 conversations")).toBeInTheDocument();
    pointer(window, "pointerup", middle(navRow("Archive")));
    await expect(dropped).toHaveBeenCalledWith(["m2", "m3"], { kind: "mailbox", mailbox: SAM_BOX, folder: { kind: "archive" } });
    await expect(navRow("Archive")).not.toHaveAttribute("data-drop-on");

    // Left over Receipts, for the screenshot.
    await dragOver(listRow("Q4 roadmap review"), navRow("Receipts"));
    await expect(navRow("Receipts")).toHaveAttribute("data-drop-on");
  },
};

const touched = fn();

/**
 * A finger that moves on a row is scrolling or swiping, not dragging: it chooses nothing, which
 * in iOS's stack would open the conversation (Aaron, 2026-11-26). Only a mouse or a trackpad
 * drags a row.
 */
export const AFingerMovingOnARow: Story = {
  args: {
    nav: <MailNav navigation={navigation} place={inbox} onSelect={fn()} onWrite={fn()} onSettings={fn()} onDrop={dropped} />,
    list: <MailListPane title="Inbox" rows={rows} selected={[]} onSelect={touched} actions={listActions} folders={navigation.folders} labels={navigation.labels} draggable />,
    reader: <MailPlaceholder>Choose a conversation.</MailPlaceholder>,
    reading: false,
  },
  parameters: { sizeClasses: ["mac"] },
  beforeEach: () => {
    touched.mockClear();
  },
  play: async ({ canvas }) => {
    const row = canvas.getByText("Q4 roadmap review");
    const start = middle(row);
    pointer(row, "pointerdown", start, "touch");
    for (let step = 1; step <= 5; step += 1) {
      const at = { clientX: start.clientX - step * 20, clientY: start.clientY };
      pointer(document.elementFromPoint(at.clientX, at.clientY) ?? document.body, "pointermove", at, "touch");
      await new Promise((resolve) => requestAnimationFrame(resolve));
    }
    pointer(window, "pointercancel", { clientX: start.clientX - 100, clientY: start.clientY }, "touch");
    await expect(touched).not.toHaveBeenCalled();
    await expect(document.documentElement).not.toHaveAttribute("data-mail-dragging");
  },
};
