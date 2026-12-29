import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Radio, RadioGroup } from "./RadioGroup.tsx";

const meta = {
  title: "Components/RadioGroup",
  component: RadioGroup,
  args: {
    label: "Theme",
    defaultValue: "paper",
    onChange: fn(),
    children: (
      <>
        <Radio value="fjord">Fjord</Radio>
        <Radio value="paper">Paper</Radio>
        <Radio value="plasma">Plasma</Radio>
      </>
    ),
  },
} satisfies Meta<typeof RadioGroup>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Arrow keys move the choice; Tab enters the group at the chosen radio and leaves it. */
export const Default: Story = {
  play: async ({ args, canvas }) => {
    await expect(canvas.getByRole("radiogroup", { name: "Theme" })).toBeVisible();
    await userEvent.tab();
    await expect(canvas.getByRole("radio", { name: "Paper" })).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    await expect(canvas.getByRole("radio", { name: "Plasma" })).toBeChecked();
    await expect(args.onChange).toHaveBeenLastCalledWith("plasma");
    await userEvent.click(canvas.getByText("Paper"));
    await expect(canvas.getByRole("radio", { name: "Paper" })).toBeChecked();
  },
};

export const Horizontal: Story = {
  args: { orientation: "horizontal", description: "Every app, built in or custom, follows the theme." },
};

export const DisabledOption: Story = {
  args: {
    label: "Who can join",
    defaultValue: "members",
    children: (
      <>
        <Radio value="members">Members of the space</Radio>
        <Radio value="invited">Only people invited</Radio>
        <Radio value="org" isDisabled>
          Anyone in the org
        </Radio>
      </>
    ),
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("radio", { name: "Anyone in the org" })).toBeDisabled();
  },
};

export const Invalid: Story = {
  args: { defaultValue: null, isInvalid: true, errorMessage: "Choose a theme." },
};

/** Choices with descriptions: each ring beside its label's first line, the choices spaced apart. */
export const Described: Story = {
  args: {
    label: "Notify me about",
    defaultValue: "mentions",
    children: (
      <>
        <Radio value="everything" description="Every new message in the channels you've joined, and all of the below.">
          Everything
        </Radio>
        <Radio value="mentions" description="Messages and mail to you, mentions of you or your groups, @channel and @here, and replies in threads you're in.">
          Mentions and direct messages
        </Radio>
        <Radio value="nothing" description="Only reminders you set, and when something is shared with you.">
          Nothing
        </Radio>
      </>
    ),
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("radio", { name: /^Everything ?, Every new message/ })).not.toBeChecked();
  },
};
