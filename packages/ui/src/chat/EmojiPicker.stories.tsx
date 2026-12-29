import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { EmojiPicker } from "./EmojiPicker.tsx";

const meta = {
  title: "Chat/Emoji picker",
  component: EmojiPicker,
  parameters: { surface: "tile" },
  args: { onPick: fn(), recent: ["👍", "🎉", "👀"] },
} satisfies Meta<typeof EmojiPicker>;

export default meta;

/** The emoji data (570 kB of JSON) loads on first use. On a CI runner busy building Rust beside
 * the stories, that has taken over 15 seconds, so wait well within the test's 60 (decision 0095). */
const EMOJI_LOAD = 30_000;
type Story = StoryObj<typeof meta>;

/** Recent first; another group from its button. */
export const Default: Story = {
  play: async ({ canvas, args }) => {
    const recent = await canvas.findByRole("listbox", { name: "Recent" }, { timeout: EMOJI_LOAD });
    await expect(within(recent).getAllByRole("option")).toHaveLength(3);
    await userEvent.click(canvas.getByRole("radio", { name: "Food and drink" }));
    const food = canvas.getByRole("listbox", { name: "Food and drink" });
    await userEvent.click(within(food).getAllByRole("option")[0] ?? food);
    await expect(args.onPick).toHaveBeenCalled();
  },
};

/** Searching by name and tag. */
export const Search: Story = {
  play: async ({ canvas, args }) => {
    await canvas.findByRole("listbox", { name: "Recent" }, { timeout: EMOJI_LOAD });
    await userEvent.type(canvas.getByRole("searchbox", { name: "Search emoji" }), "thumbs up");
    const grid = canvas.getByRole("listbox", { name: "Emoji" });
    await userEvent.click(within(grid).getByRole("option", { name: "thumbs up" }));
    await expect(args.onPick).toHaveBeenCalledWith("👍");
  },
};

export const NothingFound: Story = {
  play: async ({ canvas }) => {
    await canvas.findByRole("listbox", { name: "Recent" }, { timeout: EMOJI_LOAD });
    await userEvent.type(canvas.getByRole("searchbox", { name: "Search emoji" }), "zzzzqq");
    await expect(canvas.getByText("No emoji found")).toBeInTheDocument();
  },
};
