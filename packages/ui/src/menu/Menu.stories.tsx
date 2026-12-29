import { Archive, Copy, Ellipsis, FolderInput, Link, Pencil, Trash2 } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { Button } from "../button/Button.tsx";
import { ContextMenu, Menu, MenuItem, MenuSection, MenuSeparator, MenuTrigger, Submenu, type Point } from "./Menu.tsx";

const meta = {
  title: "Components/Menu",
  component: Menu,
  args: { onAction: fn() },
  render: (args) => (
    <MenuTrigger>
      <Button variant="secondary" icon={Ellipsis} aria-label="Document actions" />
      <Menu {...args}>
        <MenuItem id="rename" icon={Pencil} shortcut="Meta+R">
          Rename
        </MenuItem>
        <MenuItem id="duplicate" icon={Copy} shortcut="Meta+D">
          Duplicate
        </MenuItem>
        <MenuItem id="link" icon={Link} shortcut="Meta+Shift+C">
          Copy link
        </MenuItem>
        <Submenu label="Move to" icon={FolderInput} onAction={(key) => args.onAction?.(key, {})}>
          <MenuItem id="design">Design</MenuItem>
          <MenuItem id="platform">Platform</MenuItem>
          <MenuItem id="archive">Archive</MenuItem>
        </Submenu>
        <MenuItem id="archive-doc" icon={Archive} isDisabled description="Only the owner can archive">
          Archive
        </MenuItem>
        <MenuSeparator />
        <MenuItem id="delete" icon={Trash2} variant="danger" shortcut="Meta+Backspace">
          Delete
        </MenuItem>
      </Menu>
    </MenuTrigger>
  ),
} satisfies Meta<typeof Menu>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Icons, shortcuts, a disabled item with its reason, a submenu and a danger item. */
export const Open: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Document actions" }));
    const menu = within(document.body).getByRole("menu", { name: "Document actions" });
    // The shortcut is the item's description.
    await expect(within(menu).getByRole("menuitem", { name: "Rename" })).toHaveAccessibleDescription("⌘R");
    await expect(within(menu).getByRole("menuitem", { name: "Delete" })).toHaveAccessibleDescription("⌘⌫");
    await expect(within(menu).getByRole("menuitem", { name: /^Archive ?, Only the owner can archive$/ })).toHaveAttribute("aria-disabled", "true");
  },
};

/** From the keyboard: Enter opens, typing jumps, Enter acts, and focus returns to the button. */
export const Keyboard: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.tab();
    await userEvent.keyboard("{Enter}");
    const menu = within(document.body).getByRole("menu");
    await waitFor(() => expect(menu.contains(document.activeElement)).toBe(true));
    await userEvent.keyboard("d");
    await expect(within(menu).getByRole("menuitem", { name: "Duplicate" })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect((args.onAction as ReturnType<typeof fn> | undefined)?.mock.lastCall?.[0]).toBe("duplicate");
    await waitFor(() => expect(canvas.getByRole("button", { name: "Document actions" })).toHaveFocus());
  },
};

/** The right arrow opens a submenu beside its item; the left arrow closes it again. */
export const SubmenuOpen: Story = {
  parameters: { overlay: true },
  play: async ({ args, canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Document actions" }));
    const menu = within(document.body).getByRole("menu", { name: "Document actions" });
    await userEvent.hover(within(menu).getByRole("menuitem", { name: "Move to" }));
    const submenu = await within(document.body).findByRole("menu", { name: "Move to" });
    await expect(within(submenu).getAllByRole("menuitem")).toHaveLength(3);
    await userEvent.click(within(submenu).getByRole("menuitem", { name: "Platform" }));
    await expect((args.onAction as ReturnType<typeof fn> | undefined)?.mock.lastCall?.[0]).toBe("platform");
    await userEvent.click(canvas.getByRole("button", { name: "Document actions" }));
    await userEvent.hover(within(document.body).getByRole("menuitem", { name: "Move to" }));
    await within(document.body).findByRole("menu", { name: "Move to" });
  },
};

/** Sections with headings, and a section whose items are chosen like radio buttons. */
export const SectionsAndSelection: Story = {
  parameters: { overlay: true },
  render: (args) => (
    <MenuTrigger>
      <Button variant="secondary">View</Button>
      <Menu {...args} selectionMode="single" defaultSelectedKeys={["date"]}>
        <MenuSection title="Sort by">
          <MenuItem id="date">Date</MenuItem>
          <MenuItem id="sender">Sender</MenuItem>
          <MenuItem id="subject">Subject</MenuItem>
        </MenuSection>
      </Menu>
    </MenuTrigger>
  ),
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: "View" }));
    const menu = within(document.body).getByRole("menu");
    await expect(within(menu).getByRole("group", { name: "Sort by" })).toBeVisible();
    await expect(within(menu).getByRole("menuitemradio", { name: "Date" })).toHaveAttribute("aria-checked", "true");
  },
};

const contextChosen = fn();

function RightClickable() {
  const [at, setAt] = useState<Point | null>(null);
  return (
    <>
      <div
        style={{ inlineSize: "240px", blockSize: "120px", border: "1px dashed currentColor", display: "grid", placeItems: "center" }}
        onContextMenu={(event) => {
          event.preventDefault();
          setAt({ x: event.clientX, y: event.clientY });
        }}
      >
        Right-click here
      </div>
      <ContextMenu at={at} onClose={() => setAt(null)} aria-label="Row actions">
        <MenuItem id="read" onAction={() => contextChosen("read")}>
          Mark read
        </MenuItem>
        <MenuSeparator />
        <MenuItem id="delete" icon={Trash2} variant="danger" shortcut="Backspace" onAction={() => contextChosen("delete")}>
          Delete
        </MenuItem>
      </ContextMenu>
    </>
  );
}

/** A right-click menu, at the pointer, for something with no button of its own. Choosing an item acts and closes it. */
export const AtThePointer: Story = {
  render: () => <RightClickable />,
  parameters: { overlay: true },
  beforeEach: () => {
    contextChosen.mockClear();
  },
  play: async ({ canvas }) => {
    await userEvent.pointer({ keys: "[MouseRight]", target: canvas.getByText("Right-click here") });
    const menu = await within(document.body).findByRole("menu", { name: "Row actions" });
    await expect(within(menu).getByRole("menuitem", { name: /^Delete/ })).toBeInTheDocument();
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Mark read" }));
    await expect(contextChosen).toHaveBeenCalledWith("read");
    await waitFor(() => expect(within(document.body).queryByRole("menu", { name: "Row actions" })).toBeNull());
  },
};
