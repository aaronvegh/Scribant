import { Activity, FileText, Link } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { Tab, TabList, TabPanel, Tabs } from "./Tabs.tsx";

const meta = {
  title: "Components/Tabs",
  component: Tabs,
  args: { onSelectionChange: fn() },
  render: (args) => (
    <Tabs {...args}>
      <TabList aria-label="Bug 412">
        <Tab id="details">Details</Tab>
        <Tab id="activity">Activity</Tab>
        <Tab id="links">Links</Tab>
        <Tab id="history" isDisabled>
          History
        </Tab>
      </TabList>
      <TabPanel id="details">Export times out for spaces with more than 50,000 objects.</TabPanel>
      <TabPanel id="activity">Jonas Weber changed the severity to Critical.</TabPanel>
      <TabPanel id="links">Linked to pull request 1874.</TabPanel>
      <TabPanel id="history">History</TabPanel>
    </Tabs>
  ),
  parameters: { surface: "tile" },
} satisfies Meta<typeof Tabs>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Arrow keys move and choose; a disabled tab is skipped; Tab moves into the panel. */
export const Default: Story = {
  play: async ({ args, canvas }) => {
    await expect(canvas.getByRole("tablist", { name: "Bug 412" })).toBeVisible();
    await userEvent.tab();
    await expect(canvas.getByRole("tab", { name: "Details" })).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    await expect(canvas.getByRole("tab", { name: "Activity" })).toHaveAttribute("aria-selected", "true");
    await expect(canvas.getByRole("tabpanel")).toHaveTextContent("Jonas Weber changed the severity to Critical.");
    await expect(args.onSelectionChange).toHaveBeenLastCalledWith("activity");
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    await expect(canvas.getByRole("tab", { name: "Details" })).toHaveAttribute("aria-selected", "true");
    await userEvent.click(canvas.getByRole("tab", { name: "Details" }));
  },
};

export const WithIcons: Story = {
  render: (args) => (
    <Tabs {...args}>
      <TabList aria-label="Document">
        <Tab id="content" icon={FileText}>
          Content
        </Tab>
        <Tab id="activity" icon={Activity}>
          Activity
        </Tab>
        <Tab id="links" icon={Link}>
          Links
        </Tab>
      </TabList>
      <TabPanel id="content">The agenda for Thursday.</TabPanel>
      <TabPanel id="activity">Three edits today.</TabPanel>
      <TabPanel id="links">Two links.</TabPanel>
    </Tabs>
  ),
};

/** Vertical, as a settings sheet's sections; up and down arrows move. */
export const Vertical: Story = {
  render: (args) => (
    <Tabs {...args} orientation="vertical">
      <TabList aria-label="Settings">
        <Tab id="appearance">Appearance</Tab>
        <Tab id="notifications">Notifications</Tab>
        <Tab id="devices">Devices</Tab>
      </TabList>
      <TabPanel id="appearance">Theme, density and accent.</TabPanel>
      <TabPanel id="notifications">What reaches your devices.</TabPanel>
      <TabPanel id="devices">The devices enrolled for your account.</TabPanel>
    </Tabs>
  ),
  play: async ({ canvas }) => {
    await userEvent.tab();
    await userEvent.keyboard("{ArrowDown}");
    await expect(canvas.getByRole("tab", { name: "Notifications" })).toHaveAttribute("aria-selected", "true");
    await userEvent.click(canvas.getByRole("tab", { name: "Appearance" }));
  },
};
