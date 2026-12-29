import { useState, type ReactNode } from "react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

import { NotificationSettings, type NotificationLevel, type NotificationPreferences } from "./NotificationSettings.tsx";

const levelChanged = fn();
const preferencesChanged = fn();
const orgChanged = fn();

const ZONES = ["America/Toronto", "Europe/London", "Europe/Oslo", "UTC"];

const ORGS = [
  { id: "a1", name: "Northwind" },
  { id: "a2", name: "Fjordline Labs" },
];

const NONE: NotificationPreferences = { quietFrom: null, quietTo: null, timeZone: null, thisDeviceMuted: false };

/** Holds the settings as the app's live queries do, so a change shows. */
function Demo({ orgs, initial, level: start }: { orgs: typeof ORGS; initial: NotificationPreferences; level: NotificationLevel | null }): ReactNode {
  const [preferences, setPreferences] = useState(initial);
  const [level, setLevel] = useState(start);
  const [org, setOrg] = useState(orgs[0]?.id ?? "");
  return (
    <NotificationSettings
      orgs={orgs}
      org={org}
      onOrg={(next) => {
        orgChanged(next);
        setOrg(next);
      }}
      level={level}
      onLevel={(next) => {
        levelChanged(next);
        setLevel(next);
      }}
      preferences={preferences}
      onPreferences={(next) => {
        preferencesChanged(next);
        setPreferences(next);
      }}
      timeZones={ZONES}
      macTimeZone="Europe/Oslo"
    />
  );
}

const meta = {
  title: "Settings/Notifications",
  component: Demo,
  args: { orgs: [ORGS[0] ?? { id: "a1", name: "Northwind" }], initial: NONE, level: null },
  parameters: { surface: "tile" },
  beforeEach: () => {
    levelChanged.mockClear();
    preferencesChanged.mockClear();
    orgChanged.mockClear();
  },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/**
 * Nothing set, in the only org: mentions, no quiet hours, not muted. Turning quiet hours on
 * starts them at night in the Mac's time zone; choosing Everything says so; muting is this Mac's.
 */
export const Defaults: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("button", { name: /Org$/ })).toBeNull();
    await expect(canvas.getByRole("radio", { name: /^Mentions and direct messages/ })).toBeChecked();
    await userEvent.click(canvas.getByRole("radio", { name: /^Everything/ }));
    await expect(levelChanged).toHaveBeenLastCalledWith("everything");
    await userEvent.click(canvas.getByRole("switch", { name: "Quiet hours" }));
    await expect(preferencesChanged).toHaveBeenLastCalledWith({ ...NONE, quietFrom: "22:00", quietTo: "07:00", timeZone: "Europe/Oslo" });
    await expect(canvas.getByRole("group", { name: "From" })).toBeVisible();
    await userEvent.click(canvas.getByRole("switch", { name: "Mute notifications on this Mac" }));
    await expect(preferencesChanged).toHaveBeenLastCalledWith(expect.objectContaining({ thisDeviceMuted: true, quietFrom: "22:00" }));
  },
};

/** Quiet hours set, with their time zone; turning them off clears both ends. */
export const QuietHours: Story = {
  args: { initial: { quietFrom: "21:30", quietTo: "06:45", timeZone: "America/Toronto", thisDeviceMuted: true }, level: "nothing" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("radio", { name: /^Nothing/ })).toBeChecked();
    await expect(canvas.getByRole("switch", { name: "Mute notifications on this Mac" })).toBeChecked();
    await expect(canvas.getByRole("combobox", { name: "Time zone" })).toHaveValue("America/Toronto");
    await userEvent.click(canvas.getByRole("switch", { name: "Quiet hours" }));
    await expect(preferencesChanged).toHaveBeenLastCalledWith(expect.objectContaining({ quietFrom: null, quietTo: null }));
    await expect(canvas.queryByRole("group", { name: "From" })).toBeNull();
  },
};

/** Several orgs on the Mac: the org is chosen at the top. */
export const SeveralOrgs: Story = {
  args: { orgs: ORGS },
  play: async ({ canvas }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Org$/ }));
    await userEvent.click(within(document.body).getByRole("option", { name: "Fjordline Labs" }));
    await expect(orgChanged).toHaveBeenLastCalledWith("a2");
  },
};
