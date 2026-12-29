import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";

import { OrgProgress } from "./OrgProgress.tsx";

const meta = {
  title: "Shell/Org progress",
  component: OrgProgress,
  args: { org: "Northwind", received: 12400, total: 44000 },
  parameters: { surface: "tile" },
} satisfies Meta<typeof OrgProgress>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Part of the snapshot has come: the org, how much of how much, and a bar. */
export const Counting: Story = {
  play: async ({ canvas }) => {
    const bar = canvas.getByRole("progressbar", { name: "Getting Northwind…" });
    await expect(bar).toHaveAttribute("aria-valuetext", "12,400 of 44,000");
    await expect(canvas.getByText("12,400 of 44,000")).toBeVisible();
  },
};

/** The server has not yet said how large the snapshot is: the bar moves without a value. */
export const NotYetKnown: Story = {
  args: { received: 0, total: null },
  play: async ({ canvas }) => {
    const bar = canvas.getByRole("progressbar", { name: "Getting Northwind…" });
    await expect(bar).not.toHaveAttribute("aria-valuenow");
  },
};

/** Nearly in. */
export const NearlyDone: Story = {
  args: { received: 43120, total: 44000 },
};
