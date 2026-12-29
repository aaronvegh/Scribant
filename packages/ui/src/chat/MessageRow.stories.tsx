import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { budget, diagram, photo, stopped } from "../attachments/fixtures.ts";
import { PressMenuProvider, type PressMenuDescription, type PressMenuSystem } from "../menu/PressMenu.tsx";
import { LinkPreviewCard } from "./LinkPreview.tsx";
import { MessageRow } from "./MessageRow.tsx";
import { at, conversation, everything, handlers, JONAS, LENA, MAYA, mention, message, readOnly, SAM, text, withChat } from "./fixtures.tsx";

const jonas = conversation[1] ?? conversation[0];
if (jonas === undefined) {
  throw new Error("no messages");
}

const meta = {
  title: "Chat/Message",
  component: MessageRow,
  decorators: [withChat],
  parameters: { surface: "tile" },
  args: { message: jonas, can: everything, on: handlers() },
} satisfies Meta<typeof MessageRow>;

export default meta;
type Story = StoryObj<typeof meta>;

/** As in the mockup: a mention of the user stands out; reactions, and the thread's replies. */
export const Default: Story = {
  play: async ({ canvas, args }) => {
    const row = canvas.getByRole("article", { name: "Jonas Weber, 9:02 AM" });
    await expect(within(row).getByText("@Sam Ortiz")).toHaveAttribute("data-mine", "true");
    // The user's own reaction is pressed; pressing it takes it back.
    const eyes = within(row).getByRole("button", { name: "👀 2 people" });
    await expect(eyes).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(eyes);
    await expect(args.on.onReact).toHaveBeenLastCalledWith("👀", false);
    await userEvent.click(within(row).getByRole("button", { name: "4 replies" }));
    await expect(args.on.onOpenThread).toHaveBeenCalled();
  },
};

/** A thread holding replies about the user, not yet read: the count says so, and opening it reads them. */
export const RepliesForYou: Story = {
  args: { message: { ...jonas, threadMentions: 2 } },
  play: async ({ canvas, args }) => {
    const replies = canvas.getByRole("button", { name: "4 replies 2 mentions" });
    await userEvent.click(replies);
    await expect(args.on.onOpenThread).toHaveBeenCalled();
  },
};

/** The actions toolbar on focus: a quick reaction, and the ••• menu with the rest. */
export const Actions: Story = {
  parameters: { overlay: true },
  args: { on: handlers() },
  play: async ({ canvas, args }) => {
    const row = canvas.getByRole("article");
    // The toolbar is drawn once the row is pointed at (decision 0089).
    await userEvent.hover(row);
    const toolbar = await within(row).findByRole("toolbar", { name: "Message actions" });
    await userEvent.click(within(toolbar).getByRole("button", { name: "👍" }));
    await expect(args.on.onReact).toHaveBeenLastCalledWith("👍", true);
    await userEvent.click(within(toolbar).getByRole("button", { name: "More actions" }));
    const menu = await within(document.body).findByRole("menu", { name: "More actions" });
    for (const item of ["Edit", "Pin to the conversation", "Save for later", "Remind me", "Mark unread from here", "Copy link", "Delete"]) {
      await expect(within(menu).getByRole("menuitem", { name: item })).toBeInTheDocument();
    }
    await userEvent.hover(within(menu).getByRole("menuitem", { name: "Remind me" }));
    const remind = await within(document.body).findByRole("menu", { name: "Remind me" });
    await userEvent.click(within(remind).getByRole("menuitem", { name: "In an hour" }));
    await expect(args.on.onRemind).toHaveBeenCalledWith(new Date(2026, 10, 18, 15, 6));
  },
};

/** The reaction picker, in its popover: every emoji fits across without scrolling sideways. */
export const ReactionPicker: Story = {
  parameters: { overlay: true },
  args: { on: handlers() },
  play: async ({ canvas, args }) => {
    const row = canvas.getByRole("article");
    await userEvent.hover(row);
    await userEvent.click(await within(row).findByRole("button", { name: "Add a reaction" }));
    const picker = await within(document.body).findByRole("dialog", { name: "Add a reaction" });
    // The emoji data (570 kB of JSON) loads on first use, which has taken a busy CI runner over
    // 15 seconds; the test allows 60 (decision 0095).
    const grid = await within(picker).findByRole("listbox", {}, { timeout: 30_000 });
    const popover = picker.closest(".cl-popover") ?? picker;
    await waitFor(() => expect(popover.scrollWidth).toBeLessThanOrEqual(popover.clientWidth));
    await expect(grid.scrollWidth).toBeLessThanOrEqual(grid.clientWidth);
    await userEvent.click(within(grid).getAllByRole("option")[0] ?? grid);
    await expect(args.on.onReact).toHaveBeenCalled();
  },
};

/** Right-click opens the same menu; deleting asks first. */
export const DeleteAsks: Story = {
  parameters: { overlay: true },
  args: { on: handlers() },
  play: async ({ canvas, args }) => {
    await userEvent.pointer({ keys: "[MouseRight]", target: canvas.getByRole("article") });
    const menu = await within(document.body).findByRole("menu", { name: "More actions" });
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Delete" }));
    const dialog = await within(document.body).findByRole("alertdialog", { name: "Delete this message?" });
    await expect(args.on.onDelete).not.toHaveBeenCalled();
    await userEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
    await expect(args.on.onDelete).toHaveBeenCalled();
  },
};

/** The menus the system has been given, as iOS's shell would show them. */
const armed: (PressMenuDescription | null)[] = [];
const system: PressMenuSystem = { arm: (menu) => void armed.push(menu) };

/**
 * Under an iPad's pointer (decision 0134): the pointer coming over a message arms the system's
 * menu with its actions, and a secondary click leaves the page's own menu, the Mac's, shut.
 */
export const SecondaryClickUnderTheSystem: Story = {
  decorators: [
    (Story) => (
      <PressMenuProvider system={system}>
        <Story />
      </PressMenuProvider>
    ),
  ],
  play: async ({ canvas }) => {
    armed.length = 0;
    const row = canvas.getByRole("article");
    await userEvent.hover(row);
    await waitFor(() => expect(armed.at(-1)?.items.length ?? 0).toBeGreaterThan(0));
    await userEvent.pointer({ keys: "[MouseRight]", target: row });
    await expect(within(document.body).queryByRole("menu", { name: "More actions" })).toBeNull();
  },
};

/** Where the user may only read, as in an archived channel: no toolbar of reactions. */
export const ReadOnly: Story = {
  args: { can: readOnly },
  play: async ({ canvas }) => {
    await userEvent.hover(canvas.getByRole("article"));
    await expect(within(await canvas.findByRole("toolbar")).queryByRole("button", { name: "👍" })).toBeNull();
    await expect(canvas.getByRole("button", { name: "👀 2 people" })).toBeDisabled();
  },
};

/** Pinned, saved, a reminder, and edited. */
export const Marks: Story = {
  args: {
    message: message({ author: MAYA, createdAt: at(9, 10), body: text("Plan updated: freeze moves to Monday."), pinned: true, saved: true, reminder: at(9, 0, 1), edited: true }),
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Reminder tomorrow at 9:00 AM")).toBeInTheDocument();
    await expect(canvas.getByText("(edited)")).toBeInTheDocument();
  },
};

/** One on its way is dimmed, with no actions yet; one Chat refused says why and may be discarded. */
export const PendingAndRefused: Story = {
  render: (args) => (
    <>
      <MessageRow {...args} message={message({ author: SAM, createdAt: at(14, 5), body: text("On my way"), version: 0, pending: true })} />
      <MessageRow {...args} message={message({ author: SAM, createdAt: at(14, 6), body: text("@channel the build is green"), refused: {} })} refusal="this channel is archived" />
    </>
  ),
  args: { on: handlers() },
  play: async ({ canvas, args }) => {
    await expect(canvas.queryByRole("toolbar")).toBeNull();
    await expect(canvas.getByRole("status")).toHaveTextContent("Not sent: this channel is archived");
    await userEvent.click(canvas.getByRole("button", { name: "Discard" }));
    await expect(args.on.onDiscard).toHaveBeenCalled();
  },
};

/** A system notice is one quiet line. */
export const Notice: Story = {
  args: { message: message({ author: LENA, createdAt: at(8, 30), body: null, notice: "added", noticeSubject: JONAS }) },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Lena Marsh added Jonas Weber")).toBeInTheDocument();
  },
};

/** Rich text: a list, code, a quote, a link and a link's preview. */
export const RichBody: Story = {
  args: {
    message: message({
      author: JONAS,
      createdAt: at(10, 12),
      body: {
        type: "doc",
        content: [
          { type: "paragraph", content: [{ type: "text", text: "Steps for " }, mention(MAYA, "Maya"), { type: "text", text: ":" }] },
          {
            type: "orderedList",
            content: [
              { type: "listItem", content: [{ type: "paragraph", content: [{ type: "text", text: "Run " }, { type: "text", text: "cargo test", marks: [{ type: "code" }] }] }] },
              { type: "listItem", content: [{ type: "paragraph", content: [{ type: "text", text: "Read the ", marks: [] }, { type: "text", text: "release plan", marks: [{ type: "link", attrs: { href: "https://example.com/plan" } }] }] }] },
            ],
          },
          { type: "blockquote", content: [{ type: "paragraph", content: [{ type: "text", text: "Ship it when it is ", marks: [] }, { type: "text", text: "boring", marks: [{ type: "bold" }] }] }] },
          { type: "codeBlock", content: [{ type: "text", text: "git push origin main" }] },
        ],
      },
    }),
    previews: <LinkPreviewCard kind="external" href="https://example.com/plan" siteName="Example" title="Release 0.3 plan" description="What ships in 0.3, and when the freeze begins." image={null} />,
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("link", { name: "release plan" })).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: /Release 0\.3 plan/ })).toBeInTheDocument();
  },
};

export const InThread: Story = {
  args: { inThread: true, on: { ...handlers(), onOpenThread: fn() } },
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("button", { name: "4 replies" })).toBeNull();
    await waitFor(() => expect(canvas.getByRole("article")).toBeInTheDocument());
  },
};

/** A message's files, under its words: images as thumbnails, other files as chips. */
export const WithFiles: Story = {
  args: {
    message: message({ author: MAYA, createdAt: at(10, 12), body: text("Photos from the site visit, and the numbers."), attachments: [photo, diagram, budget] }),
  },
};

/** Held because a file stopped uploading: it says which, to try again or discard the message. */
export const FileStopped: Story = {
  args: {
    message: message({ author: SAM, createdAt: at(14, 2), version: 0, pending: true, body: text("Here's the plan"), attachments: [stopped] }),
    stopped: { name: "Floor plan.pdf", onRetry: fn() },
  },
  play: async ({ canvas, args }) => {
    await expect(canvas.getByRole("status")).toHaveTextContent("Not sent: “Floor plan.pdf” stopped uploading.");
    await userEvent.click(within(canvas.getByRole("status")).getByRole("button", { name: "Discard" }));
    await expect(args.on.onDiscard).toHaveBeenCalled();
  },
};
