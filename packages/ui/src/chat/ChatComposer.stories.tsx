import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { contract, photo, uploading } from "../attachments/fixtures.ts";
import { ChatComposer } from "./ChatComposer.tsx";
import { at, text, withChat } from "./fixtures.tsx";

const meta = {
  title: "Chat/Composer",
  component: ChatComposer,
  decorators: [withChat],
  parameters: { surface: "tile" },
  args: {
    placeholder: "Message #platform-dev",
    draft: null,
    onDraft: fn(),
    onSend: fn(),
    onSchedule: fn(),
  },
} satisfies Meta<typeof ChatComposer>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Typing keeps the draft once the person pauses; Enter sends. */
export const Default: Story = {
  play: async ({ canvas, args }) => {
    const box = canvas.getByRole("textbox", { name: "Message #platform-dev" });
    await userEvent.click(box);
    await userEvent.keyboard("Morning all");
    await waitFor(() => expect(args.onDraft).toHaveBeenCalled(), { timeout: 3000 });
    await userEvent.keyboard("{Enter}");
    await expect(args.onSend).toHaveBeenCalledWith(expect.objectContaining({ type: "doc" }), false);
  },
};

/** Send keeps the focus in the words, so the next message is written straight away (Aaron, 2026-11-26). */
export const SendKeepsFocus: Story = {
  play: async ({ canvas, args }) => {
    const box = canvas.getByRole("textbox", { name: "Message #platform-dev" });
    await userEvent.click(box);
    await userEvent.keyboard("Morning all");
    await userEvent.click(canvas.getByRole("button", { name: "Send" }));
    await expect(args.onSend).toHaveBeenCalled();
    await expect(box).toHaveFocus();
    await userEvent.keyboard("And another");
    await expect(box).toHaveTextContent("And another");
  },
};

/** Send's menu: tomorrow, Monday, or a chosen time. */
export const SendLater: Story = {
  parameters: { overlay: true },
  args: { draft: { body: text("Freeze starts Monday"), sendAt: null, sendId: null, pending: false, attachments: [] } },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "More ways to send" }));
    const menu = await within(document.body).findByRole("menu", { name: "More ways to send" });
    await expect(within(menu).getByRole("menuitem", { name: "Send Monday at 9:00 AM" })).toBeInTheDocument();
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Send tomorrow at 9:00 AM" }));
    await expect(args.onSchedule).toHaveBeenCalledWith(expect.objectContaining({ type: "doc" }), new Date(2026, 10, 19, 9));
  },
};

/** A scheduled draft: when it sends, Change and Cancel, and Send sends it now. */
export const Scheduled: Story = {
  args: { draft: { body: text("Freeze starts Monday"), sendAt: at(9, 0, 5), sendId: "x", pending: false, attachments: [] } },
  play: async ({ canvas, args }) => {
    await expect(canvas.getByRole("status")).toHaveTextContent("Sends Mon, Nov 23 at 9:00 AM");
    await expect(canvas.getByRole("button", { name: "Send now" })).toBeEnabled();
    await userEvent.click(canvas.getByRole("button", { name: "Cancel" }));
    await expect(args.onDraft).toHaveBeenCalledWith(expect.objectContaining({ type: "doc" }));
  },
};

/** A reply in a thread may go to the channel too. */
export const ThreadReply: Story = {
  args: { placeholder: "Reply…", alsoTo: "#platform-dev" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("checkbox", { name: "Also send to #platform-dev" })).not.toBeChecked();
  },
};

/**
 * Files attached sit above the words, with their progress; Attach shows the system's panel. A
 * message may be files alone, so Send is on.
 */
export const WithFiles: Story = {
  args: { attachments: [photo, uploading, contract], onAttach: fn(), onRemoveAttachment: fn() },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Attach files" }));
    await expect(args.onAttach).toHaveBeenCalled();
    await userEvent.click(canvas.getByRole("button", { name: "Remove Site survey.mov" }));
    await expect(args.onRemoveAttachment).toHaveBeenCalledWith(uploading.id);
    await expect(canvas.getByRole("button", { name: "Send" })).toBeEnabled();
  },
};

/** Files dragged over the conversation: the composer shows it will take them. */
export const Dropping: Story = {
  args: { attachments: [], onAttach: fn(), dropping: true },
};
