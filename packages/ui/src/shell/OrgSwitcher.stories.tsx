import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { sampleSwitcher } from "./fixtures.tsx";
import { OrgSwitcher } from "./OrgSwitcher.tsx";

const meta = {
  title: "Shell/Org switcher",
  component: OrgSwitcher,
  // It lives at the end of the Mac and iPad bar; the iPhone bar has no avatar.
  parameters: { sizeClasses: ["ipad", "mac"] },
  args: { ...sampleSwitcher, device: "mac", onSwitch: fn(), onAdd: fn(), onRemove: fn() },
} satisfies Meta<typeof OrgSwitcher>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Open: the person and the current org at the top, each org with its colour and how it is doing, then the actions. */
export const Open: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Sam Ortiz Northwind Labs" }));
    const menu = within(document.body).getByRole("menu", { name: "Sam Ortiz Northwind Labs" });
    await expect(within(menu).getByRole("group", { name: "Organisations" })).toBeVisible();
    await expect(within(menu).getByRole("menuitemradio", { name: /^Northwind Labs/ })).toHaveAttribute("aria-checked", "true");
    // Each org's status is read with its name.
    await expect(within(menu).getByRole("menuitemradio", { name: /^Fjordsoft ?, 2 waiting to send$/ })).toBeVisible();
    await expect(within(menu).getByRole("menuitem", { name: "Remove Northwind Labs from this Mac…" })).toBeVisible();
    await expect(within(menu).queryByRole("menuitem", { name: "Connect now" })).toBeNull();
  },
};

/** Choosing another org switches to it; choosing the current one does nothing. */
export const Switching: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    const button = canvas.getByRole("button", { name: "Sam Ortiz Northwind Labs" });
    await userEvent.click(button);
    await userEvent.click(within(document.body).getByRole("menuitemradio", { name: /^Northwind Labs/ }));
    await expect(args.onSwitch).not.toHaveBeenCalled();

    // From the keyboard: Enter opens on the first org, the arrow moves, Enter chooses.
    button.focus();
    await userEvent.keyboard("{Enter}");
    await userEvent.keyboard("{ArrowDown}{Enter}");
    await expect(args.onSwitch).toHaveBeenCalledWith("fjordsoft");
    // Focus returns to the button once the menu has finished closing.
    await waitFor(() => expect(button).toHaveFocus());
  },
};

/** Adding an org, and removing the current one, are the app's to do: it enrols, or asks first. */
export const Actions: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    const button = canvas.getByRole("button", { name: "Sam Ortiz Northwind Labs" });
    await userEvent.click(button);
    await userEvent.click(within(document.body).getByRole("menuitem", { name: "Add organisation…" }));
    await expect(args.onAdd).toHaveBeenCalledOnce();
    await userEvent.click(button);
    await userEvent.click(within(document.body).getByRole("menuitem", { name: "Remove Northwind Labs from this Mac…" }));
    await expect(args.onRemove).toHaveBeenCalledWith("northwind");
  },
};

/** Offline, it offers to connect now rather than wait for the next try. */
export const Offline: Story = {
  parameters: { screenshots: false },
  args: { current: "kestrel", onReconnect: fn() },
  play: async ({ args, canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Sam Ortiz Kestrel Works" }));
    await userEvent.click(within(document.body).getByRole("menuitem", { name: "Connect now" }));
    await expect(args.onReconnect).toHaveBeenCalledOnce();
  },
};

/** Before the directory arrives the person's name is not known: the avatar shows the org. */
export const BeforeTheDirectory: Story = {
  parameters: { screenshots: false },
  args: { person: "" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Northwind Labs" })).toBeVisible();
  },
};
