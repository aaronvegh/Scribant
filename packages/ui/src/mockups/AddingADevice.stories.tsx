/**
 * The Phase 3 mockup of adding a device (plan step 2, decisions 0093, 0120 and 0136; spec 5.3,
 * 10.3), redrawn under the touch idiom (decision 0132) for Aaron to approve before step 4 builds
 * its screens.
 *
 * The device the person has shows a code, which works once and for ten minutes: on the Mac in
 * Settings, Devices; on an iPhone or iPad in the same place, a screen of the system's Settings
 * sheet (0129). A new iPhone or iPad starts on Join: it scans the code, or takes its words by
 * hand, then confirms the org, and joins. An invitation's link opens the same confirmation.
 *
 * The parts are the real ones, inside a stand-in for the system's sheet and bars
 * (`system-frame/fixtures.tsx`). The code's pattern, the names and the address are invented, and
 * the camera's picture is the system's to draw.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bell, Download, MonitorSmartphone, Palette } from "lucide-react";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent } from "storybook/test";

import { DeviceList, DevicesSettings, EnterDetails, JoinOrg, JoinStart, OfferCode, ScanCode, type Device, type DeviceOffer, type JoiningOrg } from "../devices/Devices.tsx";
import { SettingsList } from "../settings/SettingsList.tsx";
import { SettingsWindow } from "../settings/SettingsWindow.tsx";
import { SystemScreen, SystemSheet } from "../system-frame/fixtures.tsx";

/** A pattern with a QR code's three corner marks and a scatter between them: not a real code. */
function pattern(size: number): boolean[][] {
  const corner = (x: number, y: number): boolean | null => {
    for (const [cx, cy] of [
      [0, 0],
      [size - 7, 0],
      [0, size - 7],
    ] as const) {
      const dx = x - cx;
      const dy = y - cy;
      if (dx >= -1 && dx <= 7 && dy >= -1 && dy <= 7) {
        if (dx < 0 || dx > 6 || dy < 0 || dy > 6) return false;
        const ring = Math.max(Math.abs(dx - 3), Math.abs(dy - 3));
        return ring !== 2;
      }
    }
    return null;
  };
  let seed = 0x2f6e2b1;
  const next = (): number => {
    seed = (seed * 1664525 + 1013904223) >>> 0;
    return seed / 0x100000000;
  };
  return Array.from({ length: size }, (_, y) => Array.from({ length: size }, (_, x) => corner(x, y) ?? next() < 0.48));
}

const FINGERPRINT = "3F9A 62C1 08D4 7BE5 A1C0 55F2 9E37 D4B8 6C02 91AF 4E7D 13B9 C5A8 2F60 D71E 8B43";

/** The link a code stands for is about 190 characters: version 9's 53 modules hold it. */
const offer: DeviceOffer = {
  modules: pattern(53),
  address: "scribant.northwind.example",
  code: "7K3QD-M0XWE-4RT9B-HZ2NV",
  fingerprint: FINGERPRINT,
  minutes: 10,
};

const onMac: readonly Device[] = [
  { id: "d1", name: "Sam’s MacBook Pro", kind: "mac", lastUsed: "", current: true },
  { id: "d2", name: "Studio iMac", kind: "mac", lastUsed: "Last used yesterday", current: false },
  { id: "d3", name: "Sam’s iPhone", kind: "iphone", lastUsed: "Last used 2 hours ago", current: false },
];

const onPhone: readonly Device[] = [
  { id: "d3", name: "Sam’s iPhone", kind: "iphone", lastUsed: "", current: true },
  { id: "d1", name: "Sam’s MacBook Pro", kind: "mac", lastUsed: "Last used 5 minutes ago", current: false },
  { id: "d2", name: "Studio iMac", kind: "mac", lastUsed: "Last used yesterday", current: false },
];

const northwind: JoiningOrg = { name: "Northwind", color: "teal", address: "scribant.northwind.example", fingerprint: FINGERPRINT };

function SettingsDevices({ adding }: { readonly adding: boolean }): ReactNode {
  const [section, setSection] = useState("devices");
  const [shown, setShown] = useState(adding);
  return (
    <SettingsWindow
      sections={[
        { id: "appearance", label: "Appearance", icon: Palette, content: null },
        { id: "notifications", label: "Notifications", icon: Bell, content: null },
        {
          id: "devices",
          label: "Devices",
          icon: MonitorSmartphone,
          content: <DevicesSettings devices={onMac} offer={shown ? offer : null} onAdd={() => setShown(true)} onDone={() => setShown(false)} onSignOut={fn()} />,
        },
      ]}
      selected={section}
      onSelect={setSection}
    />
  );
}

/** Joining, confirmed: from a scanned code or a link the key is checked; typed by hand, the person compares it. */
function Joining({ verified, device = "iphone" }: { readonly verified: boolean; readonly device?: "iphone" | "ipad" }): ReactNode {
  const [name, setName] = useState(device === "ipad" ? "iPad" : "iPhone");
  const [matches, setMatches] = useState(false);
  return (
    <SystemScreen device={device}>
      <JoinOrg org={northwind} verified={verified} matches={matches} onMatches={setMatches} deviceName={name} onDeviceName={setName} onJoin={fn()} />
    </SystemScreen>
  );
}

function ByHand(): ReactNode {
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const [own, setOwn] = useState(false);
  const [certificate, setCertificate] = useState("");
  return (
    <SystemScreen>
      <EnterDetails
        address={address}
        code={code}
        onAddress={setAddress}
        onCode={setCode}
        onContinue={fn()}
        onScan={fn()}
        ownAuthority={own}
        onOwnAuthority={setOwn}
        certificate={certificate}
        onCertificate={setCertificate}
      />
    </SystemScreen>
  );
}

const meta = {
  title: "Mockups/Adding a device",
  parameters: { frame: false, everyMode: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const phone = { sizeClasses: ["iphone"], playSize: "iphone" } as const;
const pad = { sizeClasses: ["ipad"], playSize: "ipad" } as const;

/** Settings, Devices on the Mac: the person's devices, each signed out of from here, and a way to add one. */
export const YourDevices: Story = {
  parameters: { sizeClasses: ["mac"] },
  render: () => <SettingsDevices adding={false} />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("list", { name: "Your devices" })).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Add a device…" }));
    await expect(canvas.getByRole("img", { name: "A code for your new device to scan" })).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Done" }));
    await expect(canvas.queryByRole("img", { name: "A code for your new device to scan" })).toBeNull();
  },
};

/** The Mac showing its code: what to do on the new device, how long the code lasts, and the same in words. */
export const ShowingTheCode: Story = {
  parameters: { sizeClasses: ["mac"] },
  render: () => <SettingsDevices adding />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("img", { name: "A code for your new device to scan" })).toBeVisible();
    await expect(canvas.getByText("The code works once, for the next 10 minutes, and only for you.")).toBeVisible();
  },
};

/**
 * The iPhone's Settings sheet as it opens: its sections as iOS lists them, each a screen pushed
 * in the sheet (decision 0137).
 */
export const SettingsOnThePhone: Story = {
  parameters: phone,
  render: () => (
    <SystemSheet title="Settings" done="Done">
      <SettingsList
        sections={[
          { id: "appearance", label: "Appearance", icon: Palette },
          { id: "notifications", label: "Notifications", icon: Bell },
          { id: "devices", label: "Devices", icon: MonitorSmartphone },
          { id: "updates", label: "Updates", icon: Download },
        ]}
        onOpen={fn()}
      />
    </SystemSheet>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("navigation", { name: "Settings sections" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Devices" })).toBeVisible();
  },
};

/**
 * The iPhone's Settings sheet, Devices: the devices as iOS's grouped list, this one first, and
 * Add a device under them in the tint.
 */
export const DevicesOnThePhone: Story = {
  parameters: phone,
  render: () => (
    <SystemSheet title="Devices" back="Settings" done="Done">
      <DeviceList devices={onPhone} onAdd={fn()} onSignOut={fn()} />
    </SystemSheet>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("list", { name: "Your devices" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Add a device…" })).toBeVisible();
  },
};

/**
 * The iPhone showing its code, pushed in the sheet: the code as large as the width allows, how
 * long it lasts, and its words for a Mac, which has no camera to scan with.
 */
export const ShowingTheCodeOnThePhone: Story = {
  parameters: phone,
  render: () => (
    <SystemSheet title="Add a device" back="Devices" done="Done">
      <OfferCode offer={offer} />
    </SystemSheet>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("img", { name: "A code for your new device to scan" })).toBeVisible();
    await expect(canvas.getByText(offer.code)).toBeInTheDocument();
  },
};

/** The iPad's Settings sheet, in the middle of the screen, showing the code. */
export const ShowingTheCodeOnTheIPad: Story = {
  parameters: pad,
  render: () => (
    <SystemSheet device="ipad" title="Add a device" back="Devices" done="Done">
      <OfferCode offer={offer} />
    </SystemSheet>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("img", { name: "A code for your new device to scan" })).toBeVisible();
  },
};

/**
 * A new iPhone's first screen: where its code comes from, then Scan a code, which asks for the
 * camera only now, as the person chooses it, or the details by hand.
 */
export const JoinOnThePhone: Story = {
  parameters: phone,
  render: () => (
    <SystemScreen>
      <JoinStart onScan={fn()} onByHand={fn()} />
    </SystemScreen>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "Join your team" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Scan a code" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Enter the details by hand" })).toBeVisible();
  },
};

/** The same on a new iPad, in the middle of its wider screen. */
export const JoinOnTheIPad: Story = {
  parameters: pad,
  render: () => (
    <SystemScreen device="ipad">
      <JoinStart onScan={fn()} onByHand={fn()} />
    </SystemScreen>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "Join your team" })).toBeVisible();
  },
};

/** Scanning: the system's camera at the whole screen, with where to hold the code, and what to do under it. */
export const ScanningOnThePhone: Story = {
  parameters: phone,
  render: () => (
    <SystemScreen dark>
      <ScanCode onByHand={fn()} />
    </SystemScreen>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "Scan a code" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Enter the details by hand" })).toBeVisible();
  },
};

/** The details by hand: the address and the code, as another device or an invitation gives them. */
export const EnteringTheDetails: Story = {
  parameters: phone,
  render: () => <ByHand />,
  play: async ({ canvas }) => {
    const go = canvas.getByRole("button", { name: "Continue" });
    await expect(go).toBeDisabled();
    await userEvent.type(canvas.getByRole("textbox", { name: "Address" }), "scribant.northwind.example");
    await userEvent.type(canvas.getByRole("textbox", { name: "Code" }), "7K3QD-M0XWE-4RT9B-HZ2NV");
    await expect(go).toBeEnabled();
  },
};

/**
 * Joining after a scan, or from an invitation's link: the org's name and address, its key
 * already checked against the code's, and this device's name, then Join.
 */
export const JoiningFromACode: Story = {
  parameters: phone,
  render: () => <Joining verified />,
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "Join Northwind" })).toBeVisible();
    await expect(canvas.getByText("The org's key matches the one in the code.")).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Join Northwind" })).toBeEnabled();
  },
};

/** Joining by hand: the key's fingerprint to compare with the one given, before Join will go. */
export const JoiningByHand: Story = {
  parameters: phone,
  render: () => <Joining verified={false} />,
  play: async ({ canvas }) => {
    const join = canvas.getByRole("button", { name: "Join Northwind" });
    await expect(join).toBeDisabled();
    await userEvent.click(canvas.getByRole("switch", { name: "It matches" }));
    await expect(join).toBeEnabled();
  },
};
