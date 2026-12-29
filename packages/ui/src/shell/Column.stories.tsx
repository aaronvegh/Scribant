import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Column } from "./Column.tsx";
import { renderSampleApp, sampleApps } from "./fixtures.tsx";

const chat = sampleApps[1] ?? sampleApps[0];
if (chat === undefined) {
  throw new Error("no sample apps");
}
const view = renderSampleApp(chat);

const meta = {
  title: "Shell/Column",
  component: Column,
  decorators: [
    (Story) => (
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", blockSize: "22em" }}>
        <Story />
      </div>
    ),
  ],
  args: {
    app: chat,
    title: view.title,
    navigator: view.navigator,
    children: view.content,
    focused: false,
    split: false,
    onFocus: fn(),
    onClose: fn(),
  },
} satisfies Meta<typeof Column>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Wider than 900 px the app shows its navigation as a pane; narrower, the title opens it. */
export const Default: Story = {};

/** The focused column of several, opened beside another app. */
export const FocusedBeside: Story = {
  args: { focused: true, split: true, from: "Docs" },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("from Docs")).toBeVisible();
    // The slim header names the app and what it shows, and closes the column.
    await expect(canvas.getByRole("heading", { name: view.title })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Close Chat" })).toBeVisible();
  },
};

/** In a narrow column the title is the navigator: its panel covers this column only and keeps focus inside until closed. */
export const Navigator: Story = {
  parameters: { playSize: "iphone", sizeClasses: ["iphone", "ipad"] },
  play: async ({ args, canvas }) => {
    const title = canvas.getByRole("button", { name: "#platform-dev" });
    await userEvent.click(title);
    const panel = canvas.getByRole("dialog", { name: "Chat navigation" });
    await waitFor(() => expect(panel).toContainElement(document.activeElement as HTMLElement));
    await userEvent.keyboard("{Escape}");
    await expect(canvas.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(title).toHaveFocus());

    await userEvent.click(title);
    await userEvent.click(within(canvas.getByRole("dialog")).getByRole("button", { name: "#support" }));
    await expect(canvas.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(title).toHaveFocus());

    await userEvent.click(canvas.getByRole("button", { name: "Close Chat" }));
    await expect(args.onClose).toHaveBeenCalledOnce();
    await userEvent.click(title);
  },
};
