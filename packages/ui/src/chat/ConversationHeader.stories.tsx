import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { ConversationHeader } from "./ConversationHeader.tsx";
import { platformDev, withChat } from "./fixtures.tsx";

const meta = {
  title: "Chat/Conversation header",
  component: ConversationHeader,
  decorators: [withChat],
  parameters: { surface: "tile" },
  args: { conversation: platformDev, people: 9, onStar: fn(), onDetails: fn() },
} satisfies Meta<typeof ConversationHeader>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  play: async ({ canvas, args }) => {
    await expect(canvas.getByRole("heading", { name: "#platform-dev" })).toBeInTheDocument();
    const star = canvas.getByRole("button", { name: "Starred" });
    await expect(star).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(star);
    await expect(args.onStar).toHaveBeenCalledWith(false);
    await userEvent.click(canvas.getByRole("button", { name: "9 people" }));
    await expect(args.onDetails).toHaveBeenCalled();
  },
};

export const Archived: Story = {
  args: { conversation: { ...platformDev, archived: true, starred: false, topic: null } },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Archived")).toBeInTheDocument();
  },
};

/** In a narrow column the column's title names it. */
export const Narrow: Story = {
  args: { narrow: true },
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("heading")).toBeNull();
  },
};
