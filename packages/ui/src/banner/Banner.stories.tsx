import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { Banner } from "./Banner.tsx";

const meta = {
  title: "Components/Banner",
  component: Banner,
  args: {
    tone: "outside",
    title: "From outside your team.",
    children: "dana@northwind.example came in through the mail gateway. Sender verified (SPF, DKIM). Replies leave Scribant as normal email.",
  },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "46em" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
} satisfies Meta<typeof Banner>;

export default meta;
type Story = StoryObj<typeof meta>;

/** The outside-sender notice above a message, as in the Mail mockup. It is read in place. */
export const Outside: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByText("From outside your team.")).toBeVisible();
    await expect(canvas.queryByRole("status")).toBeNull();
  },
};

export const Tones: Story = {
  render: () => (
    <div style={{ display: "flex", flexDirection: "column", gap: "0.8em" }}>
      <Banner tone="info" title="Shared with Northwind.">
        Two people outside your team can read this document.
      </Banner>
      <Banner tone="outside" title="From outside your team." />
      <Banner tone="success" title="Export ready." />
      <Banner tone="danger" title="Changes could not be saved.">
        The server did not answer. Your changes are kept on this Mac.
      </Banner>
    </div>
  ),
};

/** What can be done about it: actions, and a close button. */
export const Actions: Story = {
  args: {
    tone: "danger",
    title: "Sync stopped.",
    children: "This Mac has not reached the server for 12 minutes.",
    actions: <Button variant="secondary">Try again</Button>,
    onDismiss: fn(),
    dismissLabel: "Dismiss sync notice",
  },
  play: async ({ args, canvas }) => {
    await userEvent.tab();
    await expect(canvas.getByRole("button", { name: "Try again" })).toHaveFocus();
    await userEvent.tab();
    await expect(canvas.getByRole("button", { name: "Dismiss sync notice" })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect(args.onDismiss).toHaveBeenCalledOnce();
  },
};

/** A banner that appears while someone works is live: danger interrupts, the rest wait their turn. */
export const Live: Story = {
  parameters: { screenshots: false },
  render: () => (
    <div style={{ display: "flex", flexDirection: "column", gap: "0.8em" }}>
      <Banner tone="success" title="Export ready." live />
      <Banner tone="danger" title="Changes could not be saved." live />
    </div>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("status")).toHaveTextContent("Export ready.");
    await expect(canvas.getByRole("alert")).toHaveTextContent("Changes could not be saved.");
  },
};
