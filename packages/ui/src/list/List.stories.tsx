import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Avatar } from "../avatar/Avatar.tsx";
import { manyMessages, messages, type Message } from "../collection/fixtures.tsx";
import { List, ListItem } from "./List.tsx";

function row(message: Message) {
  return (
    <ListItem
      id={message.id}
      title={message.from}
      description={message.subject}
      emphasized={message.unread}
      trailing={message.time}
      leading={<Avatar name={message.from} color={message.color} decorative />}
    />
  );
}

const meta = {
  title: "Components/List",
  component: List<Message>,
  args: { "aria-label": "Inbox", items: messages, children: row, onSelectionChange: fn(), onAction: fn() },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "30em" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
} satisfies Meta<typeof List<Message>>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A mailbox: unread messages in bold, one selected. Arrow keys move; Enter opens. */
export const Messages: Story = {
  args: { selectionMode: "single", defaultSelectedKeys: ["m2"] },
  play: async ({ args, canvas }) => {
    const list = canvas.getByRole("grid", { name: "Inbox" });
    const rows = within(list).getAllByRole("row");
    await expect(rows).toHaveLength(messages.length);
    await userEvent.click(rows[2] ?? list);
    await expect(rows[2]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowDown}");
    await expect(rows[3]).toHaveAttribute("aria-selected", "true");
    await expect(args.onSelectionChange).toHaveBeenCalled();
    await userEvent.click(rows[1] ?? list);
  },
};

/** Multiple selection: a checkbox on each row. */
export const MultipleSelection: Story = {
  args: { selectionMode: "multiple", defaultSelectedKeys: ["m1", "m3"] },
  play: async ({ canvas }) => {
    const checkboxes = canvas.getAllByRole("checkbox");
    await expect(checkboxes).toHaveLength(messages.length);
    await userEvent.click(checkboxes[1] ?? document.body);
    await expect(checkboxes[1]).toBeChecked();
  },
};

/** Opening a row: a press, or Enter, runs the list's action. */
export const Actions: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(within(canvas.getByRole("grid")).getAllByRole("row")[0] ?? document.body);
    await expect(args.onAction).toHaveBeenLastCalledWith("m1");
    await userEvent.keyboard("{ArrowDown}{Enter}");
    await expect(args.onAction).toHaveBeenLastCalledWith("m2");
  },
};

export const Empty: Story = {
  args: { items: [], emptyMessage: "No messages in this mailbox" },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("No messages in this mailbox")).toBeVisible();
  },
};

/**
 * 10,000 messages, virtualized: only the rows on screen are in the page, and End reaches the
 * last one (spec 9.4).
 */
export const Virtualized: Story = {
  args: { items: manyMessages(10_000), virtualized: true, selectionMode: "single" },
  decorators: [
    (Story) => (
      <div style={{ blockSize: "24em" }}>
        <Story />
      </div>
    ),
  ],
  play: async ({ canvas }) => {
    const list = canvas.getByRole("grid", { name: "Inbox" });
    await expect(list).toHaveAttribute("aria-rowcount", "10000");
    await expect(within(list).getAllByRole("row").length).toBeLessThan(40);
    await userEvent.click(within(list).getAllByRole("row")[0] ?? list);
    await userEvent.keyboard("{End}");
    await waitFor(() => expect(within(list).getByRole("row", { name: /Message 10000/ })).toHaveAttribute("aria-selected", "true"));
    await userEvent.keyboard("{Home}");
    await waitFor(() => expect(within(list).getByRole("row", { name: /Message 1\b/ })).toBeVisible());
  },
};
