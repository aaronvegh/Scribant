import type { ReactNode } from "react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { Switch } from "../switch/Switch.tsx";
import { TextField } from "../text-field/TextField.tsx";
import { DialogTrigger, Sheet } from "./Dialog.tsx";

const create = fn();

/** A setting's name, and its control at the end of the row, as in the Appearance mockup. */
function Row({ id, label, children }: { readonly id: string; readonly label: string; readonly children: ReactNode }) {
  return (
    <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "1em", paddingBlock: "0.75em" }}>
      <span id={id}>{label}</span>
      {children}
    </div>
  );
}

const meta = {
  title: "Components/Sheet",
  component: Sheet,
  args: { title: "Appearance", children: null },
  render: (args) => (
    <DialogTrigger>
      <Button>Appearance…</Button>
      <Sheet {...args}>
        <Row id="density" label="Density">
          <SegmentedControl
            aria-labelledby="density"
            options={[
              { id: "comfortable", label: "Comfortable" },
              { id: "compact", label: "Compact" },
            ]}
            defaultValue="comfortable"
          />
        </Row>
        <div style={{ paddingBlock: "0.75em" }}>
          <Switch>Follow the system’s light and dark setting</Switch>
        </div>
        <p style={{ margin: 0 }}>Themes are sets of design tokens. Teams can publish their own, and every app, built-in or custom, follows the theme.</p>
      </Sheet>
    </DialogTrigger>
  ),
  beforeEach: () => {
    create.mockClear();
  },
} satisfies Meta<typeof Sheet>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Settings that apply at once: a title, a close button, no footer. On iPhone it rises from the bottom. */
export const Settings: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Appearance…" }));
    const sheet = within(document.body).getByRole("dialog", { name: "Appearance" });
    await expect(within(sheet).getByRole("button", { name: "Close" })).toBeVisible();
  },
};

/** The close button, Escape and a press on the dimmed app each close it, and focus returns. */
export const Closing: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    const opener = canvas.getByRole("button", { name: "Appearance…" });
    const closed = async () => {
      await waitFor(() => expect(within(document.body).queryByRole("dialog")).toBeNull());
      await waitFor(() => expect(opener).toHaveFocus());
    };

    await userEvent.click(opener);
    await userEvent.click(within(document.body).getByRole("button", { name: "Close" }));
    await closed();

    await userEvent.click(opener);
    await userEvent.keyboard("{Escape}");
    await closed();

    await userEvent.click(opener);
    const scrim = document.querySelector<HTMLElement>(".cl-modal-overlay");
    await userEvent.click(scrim ?? document.body);
    await closed();
  },
};

/** A task with input: Cancel and Create in the footer. A press outside does not lose what was typed. */
export const Task: Story = {
  args: { title: "New channel", isDismissable: false },
  render: (args) => (
    <DialogTrigger>
      <Button variant="primary">New channel</Button>
      <Sheet
        {...args}
        footer={(close) => (
          <>
            <Button onPress={close}>Cancel</Button>
            <Button
              variant="primary"
              onPress={() => {
                create();
                close();
              }}
            >
              Create
            </Button>
          </>
        )}
      >
        <div style={{ display: "flex", flexDirection: "column", gap: "1em" }}>
          <TextField label="Name" description="Lower case, with hyphens: platform-dev." autoFocus />
          <TextField label="Purpose" multiline rows={3} />
        </div>
      </Sheet>
    </DialogTrigger>
  ),
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "New channel" }));
    const sheet = within(document.body).getByRole("dialog", { name: "New channel" });
    const name = within(sheet).getByRole("textbox", { name: "Name" });
    await waitFor(() => expect(name).toHaveFocus());
    await userEvent.type(name, "design-review");
    const scrim = document.querySelector<HTMLElement>(".cl-modal-overlay");
    await userEvent.click(scrim ?? document.body);
    await expect(sheet).toBeVisible();
    await expect(name).toHaveValue("design-review");
    await expect(create).not.toHaveBeenCalled();
  },
};
