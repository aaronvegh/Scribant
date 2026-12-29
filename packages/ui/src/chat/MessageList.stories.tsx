import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { MessageList } from "./MessageList.tsx";
import { MessageRow } from "./MessageRow.tsx";
import { at, conversation, everything, handlers, JONAS, message, SAM, text, withChat } from "./fixtures.tsx";
import type { ChatMessage } from "./types.ts";

const on = handlers();

const meta = {
  title: "Chat/Message list",
  component: MessageList,
  decorators: [
    withChat,
    (Story) => (
      <div style={{ display: "flex", flexDirection: "column", blockSize: "34em" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
  args: {
    label: "Messages in #platform-dev",
    messages: conversation,
    atStart: true,
    start: "This is the start of #platform-dev.",
    readThrough: conversation[2]?.id ?? null,
    onLoadOlder: fn(),
    renderMessage: (message, grouped) => <MessageRow key={message.id} message={message} grouped={grouped} can={everything} on={on} />,
  },
} satisfies Meta<typeof MessageList>;

export default meta;
type Story = StoryObj<typeof meta>;

/** By day, with the unread line after the read mark; Jonas's second message runs on from his first. */
export const Default: Story = {
  play: async ({ canvas }) => {
    const feed = canvas.getByRole("feed", { name: "Messages in #platform-dev" });
    await expect(within(feed).getByText("Yesterday")).toBeInTheDocument();
    await expect(within(feed).getByText("Today")).toBeInTheDocument();
    await expect(within(feed).getByText("New")).toBeInTheDocument();
    // Grouped under Jonas's name: two articles by him, one header.
    await expect(within(feed).getAllByText("Jonas Weber")).toHaveLength(1);
  },
};

/** Older messages are still to be read back: the list asks for them at the top. */
export const MoreAbove: Story = {
  args: { atStart: false, loadingOlder: true, readThrough: null },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Loading earlier messages" })).toBeInTheDocument();
  },
};

/** A message opened from a search: scrolled to and marked for a moment, then as any other. */
export const Found: Story = {
  args: { found: { id: conversation[0]?.id ?? "", at: 1 } },
  // The mark fades, so there is no still picture of it to compare.
  parameters: { screenshots: false },
  play: async ({ canvasElement }) => {
    const id = conversation[0]?.id ?? "";
    const row = canvasElement.querySelector(`[data-message="${id}"]`);
    await expect(row).toHaveAttribute("data-found");
    await waitFor(() => expect(row).not.toHaveAttribute("data-found"), { timeout: 4000 });
  },
};

/** A long morning: Jonas, a minute apart, so that the list scrolls. */
const morning: readonly ChatMessage[] = Array.from({ length: 24 }, (_, i) => message({ author: JONAS, createdAt: at(9, i), body: text(`Step ${String(i + 1)} of the rollout is done.`) }));

/** How far `list` is from its end, in CSS pixels. */
function fromEnd(list: Element): number {
  return list.scrollHeight - list.scrollTop - list.clientHeight;
}

/**
 * The list opens at its end, with the newest message whole. It stays there as what is under it
 * grows, as a composer does while the person writes. Their own message brings the end into view
 * from wherever they were reading, and a run of their messages keeps one line each: the time in
 * the gutter, hidden until pointed at, is never taller than the words.
 */
export const StaysAtTheEnd: Story = {
  // What it shows is in its checks: where the list is scrolled to.
  parameters: { screenshots: false },
  render: function Render(args) {
    const [messages, setMessages] = useState(morning);
    const [tall, setTall] = useState(false);
    return (
      <>
        <MessageList {...args} messages={messages} readThrough={null} />
        <div style={{ minBlockSize: tall ? "9em" : "3em" }}>
          <Button onPress={() => setMessages((before) => [...before, message({ author: SAM, createdAt: at(10, 5), body: text(`Reply ${String(before.length - morning.length + 1)}`) })])}>Post</Button>
          <Button
            onPress={() => {
              // A scroll is reported a frame later, when the pane has already changed height:
              // that report must not be read as the person leaving the end.
              const list = document.querySelector(".cl-message-list");
              if (list !== null) list.scrollTop -= 1;
              setTall((was) => !was);
            }}
          >
            Grow
          </Button>
        </div>
      </>
    );
  },
  play: async ({ canvas, canvasElement }) => {
    const list = canvasElement.querySelector(".cl-message-list") as HTMLElement;
    await waitFor(() => expect(fromEnd(list)).toBeLessThan(2));

    // The composer under it grows and shrinks: still at the end.
    await userEvent.click(canvas.getByRole("button", { name: "Grow" }));
    await waitFor(() => expect(fromEnd(list)).toBeLessThan(2));
    await userEvent.click(canvas.getByRole("button", { name: "Grow" }));
    await waitFor(() => expect(fromEnd(list)).toBeLessThan(2));

    // Reading further up, the person posts: their message is brought into view, whole.
    list.scrollTop = 0;
    await waitFor(() => expect(fromEnd(list)).toBeGreaterThan(100));
    await userEvent.click(canvas.getByRole("button", { name: "Post" }));
    await waitFor(() => expect(fromEnd(list)).toBeLessThan(2));
    const first = canvas.getByText("Reply 1").closest("article") as HTMLElement;
    await expect(first.getBoundingClientRect().bottom).toBeLessThanOrEqual(list.getBoundingClientRect().bottom + 1);

    // Two more, run on under the same name: each as tall as its one line of words.
    await userEvent.click(canvas.getByRole("button", { name: "Post" }));
    await userEvent.click(canvas.getByRole("button", { name: "Post" }));
    await waitFor(() => expect(fromEnd(list)).toBeLessThan(2));
    for (const words of ["Reply 2", "Reply 3"]) {
      const row = canvas.getByText(words).closest("article") as HTMLElement;
      await expect(row).toHaveAttribute("data-grouped");
      const time = row.querySelector(".cl-message-gutter-time") as HTMLElement;
      const body = row.querySelector(".cl-message-body") as HTMLElement;
      await expect(time.getBoundingClientRect().height).toBeLessThanOrEqual(body.getBoundingClientRect().height);
    }
  },
};
