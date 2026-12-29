import { FileText, Folder, Inbox, Send, Archive, Trash2 } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Tree, TreeItem } from "./Tree.tsx";

const meta = {
  title: "Components/Tree",
  component: Tree,
  args: { "aria-label": "Folders", selectionMode: "single", onSelectionChange: fn() },
  render: (args) => (
    <Tree {...args}>
      <TreeItem id="design" title="Design" icon={Folder}>
        <TreeItem id="mockups" title="Mockups" icon={Folder}>
          <TreeItem id="home" title="Home.pen" icon={FileText} />
          <TreeItem id="chat" title="Chat.pen" icon={FileText} />
        </TreeItem>
        <TreeItem id="tokens" title="Tokens" icon={FileText} />
      </TreeItem>
      <TreeItem id="platform" title="Platform" icon={Folder}>
        <TreeItem id="runbooks" title="Runbooks" icon={Folder} />
        <TreeItem id="postmortems" title="Postmortems" icon={Folder} />
      </TreeItem>
      <TreeItem id="agenda" title="Thursday agenda" icon={FileText} />
    </Tree>
  ),
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "22em" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { surface: "tile" },
} satisfies Meta<typeof Tree>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Folders: right arrow opens a folder, left closes it; the chevron opens it too. */
export const Folders: Story = {
  args: { defaultExpandedKeys: ["design", "mockups"], defaultSelectedKeys: ["home"] },
  play: async ({ canvas }) => {
    const tree = canvas.getByRole("treegrid", { name: "Folders" });
    await expect(tree).toBeVisible();
    const platform = canvas.getByRole("row", { name: "Platform" });
    await expect(platform).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(platform);
    await userEvent.keyboard("{ArrowRight}");
    await expect(platform).toHaveAttribute("aria-expanded", "true");
    await expect(canvas.getByRole("row", { name: "Runbooks" })).toBeVisible();
    await userEvent.keyboard("{ArrowLeft}");
    await expect(platform).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(canvas.getByRole("row", { name: "Home.pen" }));
  },
};

/** Mailboxes, with unread counts and the inbox in bold. */
export const Mailboxes: Story = {
  args: { "aria-label": "Mailboxes", defaultSelectedKeys: ["inbox"] },
  render: (args) => (
    <Tree {...args}>
      <TreeItem id="inbox" title="Inbox" icon={Inbox} emphasized trailing="12" />
      <TreeItem id="sent" title="Sent" icon={Send} />
      <TreeItem id="archive" title="Archive" icon={Archive} />
      <TreeItem id="trash" title="Trash" icon={Trash2} />
    </Tree>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("row", { name: "Inbox, 12" })).toHaveAttribute("aria-selected", "true");
  },
};

export const Empty: Story = {
  args: { emptyMessage: "No folders yet" },
  render: (args) => <Tree {...args}>{[]}</Tree>,
};
