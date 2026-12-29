import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { TextField } from "./TextField.tsx";

const meta = {
  title: "Components/TextField",
  component: TextField,
  args: { label: "Channel name", placeholder: "e.g. platform-dev", onChange: fn() },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "22em" }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof TextField>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Typing goes into the field, and the field is named by its label. */
export const Default: Story = {
  play: async ({ args, canvas }) => {
    const field = canvas.getByRole("textbox", { name: "Channel name" });
    await userEvent.type(field, "design");
    await expect(field).toHaveValue("design");
    await expect(args.onChange).toHaveBeenLastCalledWith("design");
    await userEvent.clear(field);
    await userEvent.tab();
  },
};

export const WithDescription: Story = {
  args: { description: "Lowercase, without spaces. Everyone in the space can find it." },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("textbox", { name: "Channel name" })).toHaveAccessibleDescription(
      "Lowercase, without spaces. Everyone in the space can find it.",
    );
  },
};

export const Filled: Story = {
  args: { defaultValue: "platform-dev" },
};

/** A value that does not pass shows why, below the field, and the field says it is invalid. */
export const Invalid: Story = {
  args: {
    defaultValue: "Platform Dev",
    isInvalid: true,
    errorMessage: "Use lowercase letters, numbers and hyphens.",
  },
  play: async ({ canvas }) => {
    const field = canvas.getByRole("textbox", { name: "Channel name" });
    await expect(field).toHaveAttribute("aria-invalid", "true");
    await expect(field).toHaveAccessibleDescription("Use lowercase letters, numbers and hyphens.");
  },
};

/** Validation runs as the person types, and the error is read with the field. */
export const ValidatesAsYouType: Story = {
  args: {
    validationBehavior: "aria",
    validate: (value: string) => (/^[a-z0-9-]*$/.test(value) ? null : "Use lowercase letters, numbers and hyphens."),
  },
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    const field = canvas.getByRole("textbox", { name: "Channel name" });
    await userEvent.type(field, "Ops");
    await expect(field).toHaveAttribute("aria-invalid", "true");
    await expect(canvas.getByText("Use lowercase letters, numbers and hyphens.")).toBeVisible();
    await userEvent.clear(field);
    await userEvent.type(field, "ops");
    await expect(field).not.toHaveAttribute("aria-invalid");
  },
};

export const Disabled: Story = {
  args: { defaultValue: "general", isDisabled: true },
};

/** A visible label is best; when the context already says what the field is for, it can be hidden but still names it. */
export const HiddenLabel: Story = {
  args: { label: "Message", hideLabel: true, placeholder: "Message #platform-dev" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("textbox", { name: "Message" })).toBeVisible();
  },
};

export const Multiline: Story = {
  args: {
    label: "Description",
    placeholder: "What is this channel for?",
    multiline: true,
    description: "Shown at the top of the channel.",
  },
  play: async ({ canvas }) => {
    const field = canvas.getByRole("textbox", { name: "Description" });
    await expect(field.tagName).toBe("TEXTAREA");
  },
};

/** The focused field shows its ring whether it was reached by keyboard or pointer. */
export const Focused: Story = {
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("textbox", { name: "Channel name" }));
    await expect(canvas.getByRole("textbox", { name: "Channel name" })).toHaveFocus();
  },
};
