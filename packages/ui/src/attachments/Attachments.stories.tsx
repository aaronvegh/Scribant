import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { environment, withChat } from "../chat/fixtures.tsx";
import { AttachmentList } from "./Attachments.tsx";
import { archive, budget, contract, diagram, notes, photo, restricted, stopped, uploading, waiting } from "./fixtures.ts";

/** Attachments (decision 0076): under a message, and in a composer. */
const meta = {
  title: "Components/Attachments",
  component: AttachmentList,
  decorators: [withChat],
  parameters: { surface: "tile" },
  args: { variant: "message", attachments: [photo, diagram, contract, budget, archive, notes] },
} satisfies Meta<typeof AttachmentList>;

export default meta;
type Story = StoryObj<typeof meta>;

/**
 * Under a message: images as thumbnails, then a chip for each other file. Pressing a file opens
 * it; its menu opens it or saves a copy.
 */
export const Message: Story = {
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /^Renewal contract v3\.pdf ?, 1\.2 MB$/u }));
    await expect(environment.files?.open).toHaveBeenLastCalledWith(contract.id);
    await userEvent.click(canvas.getByRole("button", { name: "More for Q4 budget.xlsx" }));
    const menu = await within(document.body).findByRole("menu", { name: "More for Q4 budget.xlsx" });
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Save As…" }));
    await expect(environment.files?.save).toHaveBeenLastCalledWith(budget.id);
  },
};

/** Pressing an image shows it larger, with Open and Save As. */
export const ImageShownLarger: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Show Fjord at dusk.jpg" }));
    const sheet = await within(document.body).findByRole("dialog", { name: "Fjord at dusk.jpg" });
    await expect(within(sheet).getByRole("img", { name: "Fjord at dusk.jpg" })).toBeInTheDocument();
    await expect(within(sheet).getByRole("button", { name: "Open" })).toBeInTheDocument();
  },
};

/**
 * While this device uploads: how far along, waiting for the network, or stopped with Try
 * Again. A file the reader may not see is restricted.
 */
export const Uploading: Story = {
  args: { variant: "message", attachments: [uploading, waiting, stopped, restricted] },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("progressbar", { name: "Uploading Site survey.mov" })).toHaveAttribute("aria-valuenow", "42");
    await expect(canvas.getByText("Waiting to upload")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Try Again" }));
    await expect(environment.files?.retry).toHaveBeenCalled();
    await expect(canvas.getByRole("button", { name: "Restricted file" })).toBeDisabled();
  },
};

/** In a composer: every file a chip, each with a button to take it out. */
export const Composer: Story = {
  args: { variant: "composer", attachments: [photo, uploading, contract], onRemove: fn() },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Remove Renewal contract v3.pdf" }));
    await expect(args.onRemove).toHaveBeenCalledWith(contract.id);
  },
};
