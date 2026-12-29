import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Switch } from "./Switch.tsx";

const meta = {
  title: "Components/Switch",
  component: Switch,
  args: { children: "Follow the system's light and dark setting", onChange: fn() },
} satisfies Meta<typeof Switch>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A press toggles it at once; so does Space. */
export const Off: Story = {
  play: async ({ args, canvas }) => {
    const control = canvas.getByRole("switch", { name: "Follow the system's light and dark setting" });
    await userEvent.click(control);
    await expect(control).toBeChecked();
    await expect(args.onChange).toHaveBeenLastCalledWith(true);
    await userEvent.keyboard(" ");
    await expect(control).not.toBeChecked();
  },
};

export const On: Story = {
  args: { defaultSelected: true },
};

export const Disabled: Story = {
  args: { isDisabled: true },
};

export const DisabledOn: Story = {
  args: { isDisabled: true, defaultSelected: true },
};

export const KeyboardFocus: Story = {
  args: { defaultSelected: true },
  play: async ({ canvas }) => {
    await userEvent.tab();
    await expect(canvas.getByRole("switch", { name: "Follow the system's light and dark setting" })).toHaveFocus();
  },
};
