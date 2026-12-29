import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Checkbox, CheckboxGroup } from "./Checkbox.tsx";

const meta = {
  title: "Components/Checkbox",
  component: Checkbox,
  args: { children: "Notify me about replies", onChange: fn() },
} satisfies Meta<typeof Checkbox>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A press anywhere on the checkbox or its label toggles it; so does Space. */
export const Unchecked: Story = {
  play: async ({ args, canvas }) => {
    const box = canvas.getByRole("checkbox", { name: "Notify me about replies" });
    await userEvent.click(canvas.getByText("Notify me about replies"));
    await expect(box).toBeChecked();
    await userEvent.keyboard(" ");
    await expect(box).not.toBeChecked();
    await expect(args.onChange).toHaveBeenCalledTimes(2);
  },
};

export const Checked: Story = {
  args: { defaultSelected: true },
};

/** Part of a list is selected: "select all" shows a dash, and is announced as mixed. */
export const Indeterminate: Story = {
  args: { children: "Select all", isIndeterminate: true },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("checkbox", { name: "Select all" })).toBePartiallyChecked();
  },
};

export const Disabled: Story = {
  args: { defaultSelected: true, isDisabled: true },
};

export const DisabledUnchecked: Story = {
  args: { isDisabled: true },
};

/** The focus ring shows for keyboard focus only. */
export const KeyboardFocus: Story = {
  play: async ({ canvas }) => {
    await userEvent.tab();
    await expect(canvas.getByRole("checkbox", { name: "Notify me about replies" })).toHaveFocus();
  },
};

/** A group under one label; the label names the group for assistive technology. */
export const Group: Story = {
  render: () => (
    <CheckboxGroup label="Notify me about" defaultValue={["mentions", "replies"]} description="Notifications go to every enrolled device.">
      <Checkbox value="mentions">Mentions</Checkbox>
      <Checkbox value="replies">Replies to my messages</Checkbox>
      <Checkbox value="all">Every new message</Checkbox>
    </CheckboxGroup>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("group", { name: "Notify me about" })).toBeVisible();
    await expect(canvas.getByRole("checkbox", { name: "Mentions" })).toBeChecked();
    await expect(canvas.getByRole("checkbox", { name: "Every new message" })).not.toBeChecked();
  },
};

export const GroupInvalid: Story = {
  render: () => (
    <CheckboxGroup label="Share with" isInvalid errorMessage="Choose at least one team.">
      <Checkbox value="platform">Platform</Checkbox>
      <Checkbox value="design">Design</Checkbox>
    </CheckboxGroup>
  ),
};
