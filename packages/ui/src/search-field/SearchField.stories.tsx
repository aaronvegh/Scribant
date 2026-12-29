import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { SearchField } from "./SearchField.tsx";

const meta = {
  title: "Components/SearchField",
  component: SearchField,
  args: { label: "Search messages", hideLabel: true, placeholder: "Search", onSubmit: fn(), onClear: fn() },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "22em" }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof SearchField>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Empty, the clear button is hidden. Enter submits. */
export const Default: Story = {
  play: async ({ args, canvas }) => {
    const field = canvas.getByRole("searchbox", { name: "Search messages" });
    await userEvent.type(field, "deploy{Enter}");
    await expect(args.onSubmit).toHaveBeenCalledWith("deploy");
    await userEvent.keyboard("{Escape}");
    await expect(field).toHaveValue("");
    await userEvent.tab();
  },
};

/** With text, the clear button shows; pressing it empties the field and keeps focus there. */
export const WithText: Story = {
  args: { defaultValue: "release notes" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Clear search" })).toBeVisible();
  },
};

export const Clears: Story = {
  args: { defaultValue: "release notes" },
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Clear search" }));
    const field = canvas.getByRole("searchbox", { name: "Search messages" });
    await expect(field).toHaveValue("");
    await expect(field).toHaveFocus();
    await expect(args.onClear).toHaveBeenCalledOnce();
  },
};

export const WithLabel: Story = {
  args: { label: "Find a person", hideLabel: false, placeholder: "Name or email" },
};
