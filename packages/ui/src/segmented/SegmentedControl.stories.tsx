import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { SegmentedControl } from "./SegmentedControl.tsx";

const meta = {
  title: "Components/SegmentedControl",
  component: SegmentedControl,
  args: {
    "aria-label": "Density",
    options: [
      { id: "comfortable", label: "Comfortable" },
      { id: "compact", label: "Compact" },
    ],
    onChange: fn(),
  },
} satisfies Meta<typeof SegmentedControl>;

export default meta;
type Story = StoryObj<typeof meta>;

/** The first option is chosen to begin with; a press chooses another, and one is always chosen. */
export const Default: Story = {
  play: async ({ args, canvas }) => {
    await expect(canvas.getByRole("radiogroup", { name: "Density" })).toBeVisible();
    await expect(canvas.getByRole("radio", { name: "Comfortable" })).toBeChecked();
    await userEvent.click(canvas.getByRole("radio", { name: "Compact" }));
    await expect(canvas.getByRole("radio", { name: "Compact" })).toBeChecked();
    await expect(args.onChange).toHaveBeenLastCalledWith("compact");
    await userEvent.click(canvas.getByRole("radio", { name: "Compact" }));
    await expect(canvas.getByRole("radio", { name: "Compact" })).toBeChecked();
  },
};

/** The caller holds the value, as a settings screen does. */
export const Controlled: Story = {
  args: {
    "aria-label": "Follow the system's light and dark setting",
    options: [
      { id: "on", label: "On" },
      { id: "off", label: "Off" },
    ],
    value: "off",
  },
};

export const ThreeOptions: Story = {
  args: {
    "aria-label": "Show",
    options: [
      { id: "all", label: "All" },
      { id: "unread", label: "Unread" },
      { id: "mentions", label: "Mentions" },
    ],
    defaultValue: "unread",
  },
};

export const Disabled: Story = {
  args: { isDisabled: true },
};

export const KeyboardFocus: Story = {
  play: async ({ canvas }) => {
    await userEvent.tab();
    await expect(canvas.getByRole("radio", { name: "Comfortable" })).toHaveFocus();
  },
};
