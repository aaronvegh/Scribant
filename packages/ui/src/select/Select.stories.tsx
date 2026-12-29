import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Option } from "../option-list/OptionList.tsx";
import { Select } from "./Select.tsx";

const meta = {
  title: "Components/Select",
  component: Select,
  args: {
    label: "Severity",
    placeholder: "Choose a severity",
    onChange: fn(),
    children: (
      <>
        <Option id="critical" description="Something is down for everyone">
          Critical
        </Option>
        <Option id="high" description="A feature is broken">
          High
        </Option>
        <Option id="medium">Medium</Option>
        <Option id="low">Low</Option>
      </>
    ),
  },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "22em" }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof Select>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Placeholder: Story = {};

export const Chosen: Story = {
  args: { defaultValue: "high" },
};

/** Open, the list is under the field, at least as wide, with the chosen option marked. */
export const Open: Story = {
  args: { defaultValue: "high" },
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Severity/ }));
    const list = within(document.body).getByRole("listbox");
    await expect(within(list).getByRole("option", { name: /^High ?, A feature is broken$/ })).toHaveAttribute("aria-selected", "true");
  },
};

/** Choosing an option closes the list and shows it in the field. */
export const Chooses: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    const button = canvas.getByRole("button", { name: /Severity/ });
    await userEvent.click(button);
    await userEvent.click(within(document.body).getByRole("option", { name: "Medium" }));
    await expect(args.onChange).toHaveBeenLastCalledWith("medium");
    await expect(button).toHaveTextContent("Medium");
  },
};

/** From the keyboard: Enter opens it, typing jumps, Enter chooses, and focus returns to the field. */
export const Keyboard: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.tab();
    await userEvent.keyboard("{Enter}");
    // React Aria moves focus into the list a frame after it opens; typing before that would go to
    // the button.
    const list = within(document.body).getByRole("listbox");
    await waitFor(() => expect(list.contains(document.activeElement)).toBe(true));
    await userEvent.keyboard("l");
    await userEvent.keyboard("{Enter}");
    await expect(args.onChange).toHaveBeenLastCalledWith("low");
    // React Aria returns focus to the field a frame after the list closes.
    await waitFor(() => expect(canvas.getByRole("button", { name: /Severity/ })).toHaveFocus());
  },
};

export const Invalid: Story = {
  args: { isInvalid: true, errorMessage: "Choose a severity before filing." },
};

export const Disabled: Story = {
  args: { defaultValue: "medium", isDisabled: true },
};
