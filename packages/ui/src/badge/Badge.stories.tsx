import { Paperclip } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";

import { Badge } from "./Badge.tsx";

const meta = {
  title: "Components/Badge",
  component: Badge,
  args: { children: "Outside", tone: "outside" },
  parameters: { surface: "tile" },
} satisfies Meta<typeof Badge>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Every tone, as the mockups use them: a bug's status and priority, mail from outside. */
export const Tones: Story = {
  render: () => (
    <div style={{ display: "flex", flexWrap: "wrap", gap: "0.6em", alignItems: "center" }}>
      <Badge tone="neutral">Open</Badge>
      <Badge tone="info">In progress</Badge>
      <Badge tone="outside">Outside</Badge>
      <Badge tone="success">Fixed</Badge>
      <Badge tone="danger">High</Badge>
      <Badge tone="neutral" icon={Paperclip}>
        2 files
      </Badge>
    </div>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Outside")).toBeVisible();
    await expect(canvas.getByText("2 files")).toBeVisible();
  },
};

/** Counts: a plain count, and one that asks for attention. A single digit is as wide as it is tall. */
export const Counts: Story = {
  render: () => (
    <div style={{ display: "flex", gap: "0.6em", alignItems: "center" }}>
      <Badge tone="neutral">3</Badge>
      <Badge tone="accent">4</Badge>
      <Badge tone="accent">128</Badge>
    </div>
  ),
};
