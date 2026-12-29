/**
 * The Phase 4 mockup of setting up a new server (plan steps 2 and 6; spec 6.9, 5.3; decisions
 * 0093, 0136), for Aaron to approve before step 6 builds it: from the first command to the first
 * person enrolled. One command, in an empty directory on a machine with Docker, asks five
 * questions, writes the settings, starts the server and creates the org; it ends with the first
 * Owner's code as a QR code and a link. The Owner scans it with the iPhone app, or opens the link
 * on the Mac, joins, and the console opens on Getting started. Invented names and addresses.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn } from "storybook/test";

import { ConsoleLayout, ConsoleNav } from "../console/Console.tsx";
import { starting, withAdminPeople } from "../console/fixtures.tsx";
import { StartPage } from "../console/Start.tsx";
import { areasFor } from "../console/types.ts";
import { JoinOrg, QrCode, type JoiningOrg } from "../devices/Devices.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import type { Device } from "../shell/types.ts";
import { SystemScreen } from "../system-frame/fixtures.tsx";
import { MockWindow, sized, usePhoneScreens } from "./fixtures.tsx";
import { Good, Heading, Quiet, Strong, Terminal, TerminalQr, Typed } from "./setup/fixtures.tsx";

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
        return Math.max(Math.abs(dx - 3), Math.abs(dy - 3)) !== 2;
      }
    }
    return null;
  };
  let seed = 0x51ec7e5;
  const next = (): number => {
    seed = (seed * 1664525 + 1013904223) >>> 0;
    return seed / 0x100000000;
  };
  return Array.from({ length: size }, (_, y) => Array.from({ length: size }, (_, x) => corner(x, y) ?? next() < 0.48));
}

const FINGERPRINT = "7C21 9E4B 03AF D865 1B70 C4E2 58D9 A03F 6E14 B7C8 2A95 F01D 83E6 4C7B 9D20 E5A1";
const COMMAND = 'docker run --rm -it -v "$PWD:/install" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/aaronvegh/scribant-server:0.5 install';

function Questions(): ReactNode {
  return (
    <>
      <Quiet>sam@northwind-1:~$</Quiet> <Typed>mkdir scribant &amp;&amp; cd scribant</Typed>
      {"\n"}
      <Quiet>sam@northwind-1:~/scribant$</Quiet> <Typed>{COMMAND}</Typed>
      {"\n\n"}
      <Strong>Scribant 0.5.0</Strong>
      {"\nThis sets up a Scribant server in /home/sam/scribant. It asks five questions.\n\n"}
      <Heading>1. The server’s address</Heading>
      {"\n   The name your team’s apps connect to. Its DNS record must point at this machine.\n   › "}
      <Typed>scribant.northwind.example</Typed>
      {"\n   "}
      <Good>✓ scribant.northwind.example points at this machine (203.0.113.24).</Good>
      {"\n\n"}
      <Heading>2. Its certificate</Heading>
      {"\n   1) Let’s Encrypt, on ports 80 and 443 "}
      <Quiet>(recommended)</Quiet>
      {"\n   2) Let’s Encrypt, behind another web server on this machine\n   3) A certificate of your own\n   › "}
      <Typed>1</Typed>
      {"\n   An email for Let’s Encrypt’s warnings › "}
      <Typed>ops@northwind.example</Typed>
      {"\n   "}
      <Good>✓ Ports 80 and 443 are free.</Good>
      {"\n\n"}
      <Heading>3. Where files are kept</Heading>
      {"\n   1) On this machine, in a Docker volume "}
      <Quiet>(fine to start; you can move them later)</Quiet>
      {"\n   2) In an S3 bucket\n   › "}
      <Typed>1</Typed>
      {"\n\n"}
      <Heading>4. Your org</Heading>
      {"\n   Its name › "}
      <Typed>Northwind</Typed>
      {"\n   Your name › "}
      <Typed>Sam Ortiz</Typed>
      {"\n\n"}
      <Heading>5. The master key’s passphrase</Heading>
      {"\n   Everything the server keeps is sealed with a key that this passphrase opens.\n   "}
      <Strong>No backup can be restored without it, and nobody, including us, can recover it.</Strong>
      {"\n\n      "}
      <Strong>ember-falcon-quartz-lantern-meadow-orbit-saddle-thistle</Strong>
      {"\n\n   Store it in a password manager now, apart from your backups.\n   Type its last word to show you have it › "}
      <Typed>thistle</Typed>
      {"\n\n"}
    </>
  );
}

function Running(): ReactNode {
  return (
    <>
      {"Writing the settings ......... "}
      <Good>done</Good>
      {"\nStarting the server .......... "}
      <Good>done</Good>
      {"\nGetting the certificate ...... "}
      <Good>done</Good>
      {"\nCreating Northwind ........... "}
      <Good>done</Good>
      {"\n\n"}
      <Strong>Scribant is running at https://scribant.northwind.example</Strong>
      {"\n\nJoin as Northwind’s first Owner: scan this with the Scribant app on your iPhone,\nor open the link below on your Mac.\n\n"}
      <TerminalQr>
        <QrCode modules={pattern(41)} label="The first Owner’s code" />
      </TerminalQr>
      {"\n  scribant://enrol?address=scribant.northwind.example&fingerprint=7c219e4b03afd865…&code=4WQ7N-K2HXD-9MTRC-B6ZP3\n\n  It works once, in the next 24 hours.\n  The org’s key: "}
      <Strong>{FINGERPRINT}</Strong>
      {"\n\n"}
      <Quiet>
        {"Your settings and secrets are in /home/sam/scribant. Keep the directory; upgrades and backups use it.\nNext: in the app, open Admin, then Getting started.\n"}
      </Quiet>
      <Quiet>sam@northwind-1:~/scribant$</Quiet> <span className="story-terminal-typed">▌</span>
    </>
  );
}

const northwind: JoiningOrg = { name: "Northwind", color: "teal", address: "scribant.northwind.example", fingerprint: FINGERPRINT };

function Joining(): ReactNode {
  const [name, setName] = useState("Sam’s iPhone");
  return (
    <SystemScreen>
      <JoinOrg org={northwind} verified matches={false} onMatches={fn()} deviceName={name} onDeviceName={setName} onJoin={fn()} />
    </SystemScreen>
  );
}

function GettingStarted({ device = "mac" }: { readonly device?: Device }): ReactNode {
  const t = useStrings();
  const title = t("console-area-start");
  const screens = usePhoneScreens(device, "list", t("console-nav"), title, { listTitled: true });
  const nav = <ConsoleNav org="Northwind" role="owner" areas={areasFor("owner", true)} area="start" waiting={{}} onSelect={fn()} />;
  const page = <StartPage org="Northwind" state={starting} onStep={fn()} onHide={fn()} />;
  return <MockWindow device={device} admin open="admin" view={{ title, navigator: nav, ownBar: true, content: <ConsoleLayout nav={nav} detail={page} reading={false} phone={screens.phone} /> }} />;
}

const meta = {
  title: "Mockups/Server setup",
  decorators: [withAdminPeople],
  parameters: { frame: false, largeText: false, sizeClasses: ["mac"], everyMode: false },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** 1. The command, and its five questions: the address, the certificate, where files go, the org, and the passphrase. */
export const Install: Story = {
  render: () => (
    <Terminal title="sam@northwind-1: ~/scribant">
      <Questions />
    </Terminal>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("5. The master key’s passphrase")).toBeInTheDocument();
  },
};

/** 2. It writes the settings, starts the server and creates the org, then shows the first Owner's code. */
export const Ready: Story = {
  render: () => (
    <Terminal title="sam@northwind-1: ~/scribant">
      <Running />
    </Terminal>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Scribant is running at https://scribant.northwind.example")).toBeInTheDocument();
  },
};

/** 3. On the iPhone, the code scanned: the org's key checked, and the device named. */
export const JoinAsOwner: Story = {
  render: () => <Joining />,
  parameters: sized("iphone"),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Join Northwind" })).toBeEnabled();
  },
};

/** 4. Joined: the console opens on Getting started, with what is worth doing first. */
export const GettingStartedOnMac: Story = {
  render: () => <GettingStarted />,
  parameters: { everyMode: true },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("2 of 7 done")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Set up backups" })).toBeInTheDocument();
  },
};

/** Getting started on the iPhone. */
export const GettingStartedOnIphone: Story = {
  render: () => <GettingStarted device="iphone" />,
  parameters: sized("iphone"),
};
