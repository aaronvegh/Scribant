import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { ConversationNav } from "./ConversationNav.tsx";
import { JONAS, list, people, withChat } from "./fixtures.tsx";

const meta = {
  title: "Chat/Navigation",
  component: ConversationNav,
  decorators: [
    withChat,
    (Story) => (
      <div style={{ blockSize: "40em", inlineSize: "min(17em, 100%)" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
  args: {
    list,
    selected: "c1",
    onSelect: fn(),
    people,
    onMessagePerson: fn(),
    onNewChannel: fn(),
    onNewMessage: fn(),
    online: new Set([JONAS]),
  },
} satisfies Meta<typeof ConversationNav>;

export default meta;
type Story = StoryObj<typeof meta>;

/** As in the mockup: starred, spaces, direct messages; badges stand out for mentions. */
export const Default: Story = {
  play: async ({ canvas, args }) => {
    const nav = canvas.getByRole("group", { name: "Conversations" });
    await expect(within(nav).getByRole("option", { name: "platform-dev, 2 unread, 1 about you" })).toHaveAttribute("aria-selected", "true");
    await userEvent.click(within(nav).getByRole("option", { name: "sync-engine, 1 unread" }));
    await expect(args.onSelect).toHaveBeenCalledWith("c3");
    // Down from a section's last row goes on to the next section's first.
    await userEvent.click(within(nav).getByRole("option", { name: "support, 3 unread" }));
    await userEvent.keyboard("{ArrowDown}");
    await expect(within(nav).getByRole("option", { name: "launch-copy" })).toHaveFocus();
    // Each space's "+" starts a channel there; Direct messages' starts a conversation.
    await userEvent.click(canvas.getByRole("button", { name: "New channel in Website" }));
    await expect(args.onNewChannel).toHaveBeenCalledWith("s2");
    await userEvent.click(canvas.getByRole("button", { name: "New message" }));
    await expect(args.onNewMessage).toHaveBeenCalled();
  },
};

/** Only what is unread, or about the user. */
export const Filters: Story = {
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("radio", { name: "Mentions 2" }));
    const nav = canvas.getByRole("group", { name: "Conversations" });
    await expect(within(nav).getAllByRole("option")).toHaveLength(2);
    await userEvent.click(canvas.getByRole("radio", { name: "Unread 5" }));
    await expect(within(nav).getAllByRole("option")).toHaveLength(5);
  },
};

/** Jump to: conversations, channels to join, and people to message. */
export const JumpTo: Story = {
  play: async ({ canvas, args }) => {
    await userEvent.type(canvas.getByRole("searchbox", { name: "Jump to a channel or person" }), "i");
    const nav = canvas.getByRole("group", { name: "Conversations" });
    await expect(within(nav).getByRole("option", { name: /^hiring/ })).toBeInTheDocument();
    await userEvent.clear(canvas.getByRole("searchbox"));
    await userEvent.type(canvas.getByRole("searchbox"), "len");
    await userEvent.click(within(canvas.getByRole("group", { name: "Conversations" })).getByRole("option", { name: "Lena Marsh" }));
    await expect(args.onMessagePerson).toHaveBeenCalled();
  },
};

/** Nothing yet. */
export const Empty: Story = {
  args: { list: { starred: [], spaces: [], direct: [], others: [] }, selected: null },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("No conversations yet. Make a channel, or message someone.")).toBeInTheDocument();
  },
};
