import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { withChat } from "../chat/fixtures.tsx";
import { candidates, mine, navigation, settings, settingsHandlers, support } from "./fixtures.tsx";
import { MailSettingsSheet } from "./MailSettingsSheet.tsx";

const meta = {
  title: "Mail/Sheets",
  decorators: [withChat],
  parameters: { overlay: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const settingsSheet = (tab: "signatures" | "rules" | "away" | "tags" | "delegates") => (
  <MailSettingsSheet
    isOpen
    onOpenChange={fn()}
    settings={settings}
    mailboxes={[mine, support]}
    folders={navigation.folders}
    labels={navigation.labels}
    candidates={candidates}
    on={settingsHandlers()}
    tab={tab}
  />
);

/** Signatures, one for each mailbox the user sends from. */
export const SettingsSignatures: Story = {
  render: () => settingsSheet("signatures"),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Mail settings" });
    await expect(within(sheet).getByRole("tab", { name: "Signatures" })).toHaveAttribute("aria-selected", "true");
  },
};

/** Rules in words, and a new one that needs a condition and an action before it saves. */
export const SettingsRules: Story = {
  render: () => settingsSheet("rules"),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Mail settings" });
    await expect(within(sheet).getByText(/move it to .*Receipts.* and mark it read/)).toBeInTheDocument();
    await userEvent.click(within(sheet).getByRole("button", { name: "New rule" }));
    const save = within(sheet).getByRole("button", { name: "Save" });
    await expect(save).toBeDisabled();
    await userEvent.type(within(sheet).getByRole("textbox", { name: "Subject contains" }), "invoice");
    await userEvent.click(within(sheet).getByRole("checkbox", { name: "Star it" }));
    await expect(save).toBeEnabled();
  },
};

/** The out-of-office reply, turned on. */
export const SettingsAway: Story = {
  render: () => settingsSheet("away"),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Mail settings" });
    await userEvent.click(within(sheet).getByRole("switch", { name: "Reply while I'm away" }));
    await expect(within(sheet).getByRole("textbox", { name: "Subject" })).toHaveValue("Out of office");
  },
};

/** Folders and labels, renamed, deleted and made. */
export const SettingsFoldersAndLabels: Story = {
  render: () => settingsSheet("tags"),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Mail settings" });
    await expect(within(sheet).getByRole("button", { name: "Delete Clients" })).toBeInTheDocument();
  },
};

/** Delegates: Priya reads and sends Sam's mail. */
export const SettingsDelegates: Story = {
  render: () => settingsSheet("delegates"),
  play: async () => {
    const sheet = within(document.body).getByRole("dialog", { name: "Mail settings" });
    await expect(within(sheet).getByRole("row", { name: /Priya Nair/ })).toBeInTheDocument();
  },
};
