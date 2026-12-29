import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { Dialog, DialogTrigger } from "./Dialog.tsx";

const remove = fn();

const meta = {
  title: "Components/Dialog",
  component: Dialog,
  args: {
    title: "Delete #platform-dev?",
    children: "Its messages and files are deleted for everyone in the channel. This cannot be undone.",
    actions: (close) => (
      <>
        <Button onPress={close} autoFocus>
          Cancel
        </Button>
        <Button
          variant="danger"
          onPress={() => {
            remove();
            close();
          }}
        >
          Delete channel
        </Button>
      </>
    ),
  },
  render: (args) => (
    <DialogTrigger>
      <Button variant="danger">Delete channel…</Button>
      <Dialog {...args} />
    </DialogTrigger>
  ),
  beforeEach: () => {
    remove.mockClear();
  },
} satisfies Meta<typeof Dialog>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Open: an alert dialog named by its question and described by its text, with Cancel focused. */
export const Open: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Delete channel…" }));
    const dialog = within(document.body).getByRole("alertdialog", { name: "Delete #platform-dev?" });
    await expect(dialog).toHaveAccessibleDescription(/cannot be undone/);
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus());
  },
};

/** Answering closes it and returns focus to the button that opened it. */
export const Answer: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    const opener = canvas.getByRole("button", { name: "Delete channel…" });
    await userEvent.click(opener);
    await userEvent.click(within(document.body).getByRole("button", { name: "Delete channel" }));
    await expect(remove).toHaveBeenCalledOnce();
    await waitFor(() => expect(within(document.body).queryByRole("alertdialog")).toBeNull());
    await waitFor(() => expect(opener).toHaveFocus());
  },
};

/** Escape cancels; a press on the dimmed app does not, since an answer is expected. */
export const Cancel: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Delete channel…" }));
    const dialog = within(document.body).getByRole("alertdialog");
    const scrim = document.querySelector<HTMLElement>(".cl-modal-overlay");
    await userEvent.click(scrim ?? document.body);
    await expect(dialog).toBeVisible();
    // Focus stays in the dialog, so Escape still reaches it.
    await waitFor(() => expect(dialog).toContainElement(document.activeElement as HTMLElement));
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(within(document.body).queryByRole("alertdialog")).toBeNull());
    await expect(remove).not.toHaveBeenCalled();
  },
};
