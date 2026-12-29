import { Plus, Settings, Trash2 } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Button } from "./Button.tsx";

const meta = {
  title: "Components/Button",
  component: Button,
  args: {
    children: "Open side by side",
    onPress: fn(),
  },
} satisfies Meta<typeof Button>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Primary: Story = {
  args: { variant: "primary" },
  play: async ({ args, canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Open side by side" }));
    await expect(args.onPress).toHaveBeenCalledOnce();
  },
};

export const Secondary: Story = {
  args: { variant: "secondary", children: "Cancel" },
};

export const Quiet: Story = {
  args: { variant: "quiet", children: "Show all" },
};

export const Danger: Story = {
  args: { variant: "danger", icon: Trash2, children: "Delete for everyone" },
};

export const WithIcon: Story = {
  args: { variant: "primary", icon: Plus, children: "New space" },
};

export const IconOnly: Story = {
  args: { variant: "quiet", icon: Settings, children: undefined, "aria-label": "Settings" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Settings" })).toBeVisible();
  },
};

export const Disabled: Story = {
  args: { variant: "primary", isDisabled: true },
  play: async ({ args, canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Open side by side" }), { pointerEventsCheck: 0 });
    await expect(args.onPress).not.toHaveBeenCalled();
  },
};

/** The focus ring shows for keyboard focus only, and Space and Enter press the button. */
export const KeyboardFocus: Story = {
  args: { variant: "primary" },
  play: async ({ args, canvas }) => {
    await userEvent.tab();
    await expect(canvas.getByRole("button", { name: "Open side by side" })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await userEvent.keyboard(" ");
    await expect(args.onPress).toHaveBeenCalledTimes(2);
  },
};
