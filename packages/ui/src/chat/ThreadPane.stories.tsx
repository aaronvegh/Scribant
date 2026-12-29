import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Column } from "../shell/Column.tsx";
import { sampleApps } from "../shell/fixtures.tsx";
import { ChatComposer } from "./ChatComposer.tsx";
import { MessageRow } from "./MessageRow.tsx";
import { ThreadPane } from "./ThreadPane.tsx";
import { at, conversation, everything, handlers, MAYA, message, PRIYA, SAM, text, withChat } from "./fixtures.tsx";

const on = handlers();
const root = conversation[1] ?? conversation[0];
if (root === undefined) {
  throw new Error("no messages");
}
const replies = [
  message({ author: SAM, createdAt: at(9, 14), body: text("Looking now. Does it cover the case where the token expires mid-sleep?") }),
  message({ author: MAYA, createdAt: at(9, 26), body: text("If this merges by Friday I'll keep the Monday freeze.") }),
  message({ author: PRIYA, createdAt: at(9, 31), body: text("I can verify on the old MacBook after lunch.") }),
];

const meta = {
  title: "Chat/Thread",
  component: ThreadPane,
  decorators: [
    withChat,
    (Story) => (
      <div style={{ blockSize: "40em", inlineSize: "min(100%, 24em)" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
  args: {
    root: <MessageRow message={root} inThread can={everything} on={on} />,
    replyCount: replies.length,
    replies: replies.map((m) => <MessageRow key={m.id} message={m} inThread can={everything} on={on} />),
    composer: <ChatComposer placeholder="Reply…" draft={null} onDraft={fn()} onSend={fn()} onSchedule={fn()} alsoTo="#platform-dev" />,
    onClose: fn(),
  },
} satisfies Meta<typeof ThreadPane>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  play: async ({ canvas, args }) => {
    await expect(canvas.getByText("3 replies")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Close the thread" }));
    await expect(args.onClose).toHaveBeenCalled();
  },
};

/** In a narrow column it takes the conversation's place, with a way back. */
export const Narrow: Story = {
  args: { narrow: true },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Back to the conversation" })).toBeInTheDocument();
  },
};

/** The message is gone. */
export const Gone: Story = {
  args: { root: null, replyCount: 0, replies: null },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("This message is gone.")).toBeInTheDocument();
  },
};

/**
 * A screen of iOS's stack (decision 0127): the system's bar names the thread and goes back, so
 * the thread draws no heading of its own (Aaron, 2026-11-26).
 */
export const Stacked: Story = {
  render: (args) => {
    const app = sampleApps[1] ?? sampleApps[0];
    if (app === undefined) throw new Error("no sample apps");
    return (
      <Column app={app} title="Thread" focused={false} split={false} system={{ stacked: true }} onFocus={fn()} onClose={fn()}>
        <ThreadPane {...args} />
      </Column>
    );
  },
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.getByText("3 replies")).toBeInTheDocument();
    // Drawn or not, as the person sees it: a query by role skips anything marked hidden, even
    // while a stylesheet still draws it.
    const header = canvasElement.querySelector(".cl-thread-header");
    await expect(header).not.toBeNull();
    await expect(header === null ? "" : getComputedStyle(header).display).toBe("none");
  },
};
