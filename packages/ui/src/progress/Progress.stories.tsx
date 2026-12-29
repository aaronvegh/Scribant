import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";

import { ProgressBar, Spinner } from "./Progress.tsx";

const meta = {
  title: "Components/Progress",
  component: ProgressBar,
  args: { label: "Uploading northwind-it-questions.pdf", value: 42 },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "24em" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
} satisfies Meta<typeof ProgressBar>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A known amount: the label, the percentage, and a bar. */
export const Determinate: Story = {
  play: async ({ canvas }) => {
    const bar = canvas.getByRole("progressbar", { name: "Uploading northwind-it-questions.pdf" });
    await expect(bar).toHaveAttribute("aria-valuenow", "42");
    await expect(bar).toHaveAttribute("aria-valuetext", "42%");
    await expect(canvas.getByText("42%")).toBeVisible();
  },
};

/** The value in words, shown and read in place of the percentage. */
export const ValueLabel: Story = {
  args: { label: "Importing mail", value: 3, maxValue: 12, valueLabel: "3 of 12 mailboxes" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar")).toHaveAttribute("aria-valuetext", "3 of 12 mailboxes");
  },
};

/** An unknown end: the bar moves, with no value. With reduced motion it pulses in place. */
export const Indeterminate: Story = {
  args: { label: "Preparing export", isIndeterminate: true },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Preparing export" })).not.toHaveAttribute("aria-valuenow");
  },
};

/** A short wait in place, the size of the text beside it. */
export const SpinnerInline: Story = {
  name: "Spinner",
  render: () => (
    <p style={{ display: "flex", alignItems: "center", gap: "0.5em", margin: 0 }}>
      <Spinner aria-label="Loading older messages" />
      Loading older messages
    </p>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Loading older messages" })).toBeVisible();
  },
};
