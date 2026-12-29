import { Archive, Clock } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { Tooltip } from "./Tooltip.tsx";

const meta = {
  title: "Components/Tooltip",
  component: Tooltip,
  args: { content: "Archive (⌘E)", children: <Button variant="quiet" icon={Archive} aria-label="Archive" /> },
  render: (args) => (
    <div style={{ display: "flex", gap: "0.5em", paddingBlockStart: "3em" }}>
      <Tooltip {...args} />
      <Tooltip content="Snooze until tomorrow">
        <Button variant="quiet" icon={Clock} aria-label="Snooze" />
      </Tooltip>
    </div>
  ),
} satisfies Meta<typeof Tooltip>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A pointer resting on a button shows its tooltip, which describes the button. */
export const Hover: Story = {
  parameters: { overlay: true },
  play: async ({ canvas, canvasElement }) => {
    const archive = canvas.getByRole("button", { name: "Archive" });
    // A mouse moves over the page before it reaches the button; React Aria shows a tooltip on hover
    // only once it has seen the mouse move.
    await userEvent.hover(canvasElement);
    await userEvent.hover(archive);
    // It shows after its 700 ms delay; a busy CI runner can take seconds longer (decision 0095).
    const tooltip = await within(document.body).findByRole("tooltip", {}, { timeout: 10_000 });
    await expect(tooltip).toHaveTextContent("Archive (⌘E)");
    await expect(archive).toHaveAccessibleDescription("Archive (⌘E)");
  },
};

/** Keyboard focus shows the tooltip at once; Escape hides it, and moving on hides it too. */
export const Keyboard: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.tab();
    await expect(canvas.getByRole("button", { name: "Archive" })).toHaveFocus();
    await expect(within(document.body).getByRole("tooltip")).toHaveTextContent("Archive (⌘E)");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(within(document.body).queryByRole("tooltip")).toBeNull());
    await userEvent.tab();
    await expect(within(document.body).getByRole("tooltip")).toHaveTextContent("Snooze until tomorrow");
  },
};
