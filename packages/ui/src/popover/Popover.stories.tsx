import { ListFilter } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { Checkbox, CheckboxGroup } from "../checkbox/Checkbox.tsx";
import { DialogTrigger } from "../dialog/Dialog.tsx";
import { Popover } from "./Popover.tsx";

const meta = {
  title: "Components/Popover",
  component: Popover,
  args: { title: "Show mail", children: null },
  render: (args) => (
    <DialogTrigger>
      <Button icon={ListFilter}>Filters</Button>
      <Popover title={args.title ?? "Show mail"}>
        {(close) => (
          <>
            <CheckboxGroup label="Mail to show" hideLabel defaultValue={["unread"]}>
              <Checkbox value="unread">Unread</Checkbox>
              <Checkbox value="outside">From outside</Checkbox>
              <Checkbox value="attachments">With attachments</Checkbox>
            </CheckboxGroup>
            <div style={{ display: "flex", justifyContent: "flex-end" }}>
              <Button variant="primary" onPress={close}>
                Done
              </Button>
            </div>
          </>
        )}
      </Popover>
    </DialogTrigger>
  ),
} satisfies Meta<typeof Popover>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Opened by its button: a dialog named by its title, under the button. */
export const Open: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Filters" }));
    const dialog = within(document.body).getByRole("dialog", { name: "Show mail" });
    await expect(within(dialog).getByRole("checkbox", { name: "Unread" })).toBeChecked();
  },
};

/** Focus moves in and stays there; Escape closes and focus returns to the button. */
export const Keyboard: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    const button = canvas.getByRole("button", { name: "Filters" });
    await userEvent.tab();
    await userEvent.keyboard("{Enter}");
    const dialog = within(document.body).getByRole("dialog", { name: "Show mail" });
    await waitFor(() => expect(dialog).toContainElement(document.activeElement as HTMLElement));
    await userEvent.tab();
    await userEvent.tab();
    await userEvent.tab();
    await userEvent.tab();
    await expect(dialog).toContainElement(document.activeElement as HTMLElement);
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(within(document.body).queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(button).toHaveFocus());
  },
};

/** Content can close its popover: Done. */
export const Done: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Filters" }));
    await userEvent.click(within(document.body).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(within(document.body).queryByRole("dialog")).toBeNull());
  },
};
