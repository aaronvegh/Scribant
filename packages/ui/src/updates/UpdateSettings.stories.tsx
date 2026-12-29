import { useState, type ReactNode } from "react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent } from "storybook/test";

import { UpdateSettings, type UpdateChannel, type UpdateStatus } from "./UpdateSettings.tsx";

const channelChanged = fn();
const checked = fn();
const restarted = fn();

/** 15 November 2026, 14:30 UTC: fixed, so the screenshots do not change from day to day. */
const LAST_CHECKED = Date.UTC(2026, 10, 15, 14, 30);

/** Holds the channel as the app does, so choosing one shows it chosen. */
function Demo({
  available,
  status,
  initial,
  lastChecked,
}: {
  available: boolean;
  status: UpdateStatus;
  initial: UpdateChannel;
  lastChecked: number | null;
}): ReactNode {
  const [channel, setChannel] = useState(initial);
  return (
    <UpdateSettings
      available={available}
      version="0.1.0"
      build="57"
      channel={channel}
      status={status}
      lastChecked={lastChecked}
      onChannelChange={(next) => {
        channelChanged(next);
        setChannel(next);
      }}
      onCheck={checked}
      onRestart={restarted}
    />
  );
}

const meta = {
  title: "Settings/Updates",
  component: Demo,
  args: { available: true, status: { kind: "idle" }, initial: "stable", lastChecked: LAST_CHECKED },
  parameters: { surface: "tile" },
  beforeEach: () => {
    channelChanged.mockClear();
    checked.mockClear();
    restarted.mockClear();
  },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Waiting for the next check, on Stable. Choosing Nightly says so; Check Now asks for a check. */
export const Waiting: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByText("0.1.0 (build 57)")).toBeVisible();
    await expect(canvas.getByRole("radio", { name: /^Stable/ })).toBeChecked();
    await userEvent.click(canvas.getByRole("radio", { name: /^Nightly/ }));
    await expect(channelChanged).toHaveBeenLastCalledWith("nightly");
    await expect(canvas.getByRole("radio", { name: /^Nightly/ })).toBeChecked();
    await userEvent.click(canvas.getByRole("button", { name: "Check Now" }));
    await expect(checked).toHaveBeenCalledOnce();
  },
};

/** Checking: Check Now waits until the check is done. */
export const Checking: Story = {
  args: { status: { kind: "checking" } },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("status")).toHaveTextContent("Checking for updates…");
    await expect(canvas.getByRole("button", { name: "Check Now" })).toBeDisabled();
  },
};

export const UpToDate: Story = {
  args: { status: { kind: "upToDate" }, initial: "beta" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("status")).toHaveTextContent("Scribant is up to date.");
    await expect(canvas.getByRole("radio", { name: /^Beta/ })).toBeChecked();
  },
};

/** Downloading, two fifths of the way. */
export const Downloading: Story = {
  args: { status: { kind: "downloading", received: 4_000_000, total: 10_000_000 } },
  play: async ({ canvas }) => {
    const bar = canvas.getByRole("progressbar", { name: "Downloading the update" });
    await expect(bar).toHaveAttribute("aria-valuenow", "4000000");
    await expect(canvas.getByRole("button", { name: "Check Now" })).toBeDisabled();
  },
};

/** Ready: it installs on quit, or now with a restart. */
export const Ready: Story = {
  args: { status: { kind: "ready", version: "0.2.0" }, initial: "nightly" },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("status")).toHaveTextContent("Scribant 0.2.0 is ready.");
    await expect(canvas.queryByRole("button", { name: "Check Now" })).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: "Restart to Update" }));
    await expect(restarted).toHaveBeenCalledOnce();
  },
};

export const Failed: Story = {
  args: { status: { kind: "failed" } },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("status")).toHaveTextContent("Scribant couldn’t check for updates.");
    await expect(canvas.getByRole("button", { name: "Check Now" })).toBeEnabled();
  },
};

/** A build made on a developer's Mac: it says so, and nothing can be chosen. */
export const NotUpdating: Story = {
  args: { available: false, lastChecked: null },
  play: async ({ canvas }) => {
    await expect(canvas.getByText(/doesn’t update itself/)).toBeVisible();
    await expect(canvas.getByRole("radio", { name: /^Stable/ })).toBeDisabled();
    await expect(canvas.queryByRole("button")).toBeNull();
  },
};
