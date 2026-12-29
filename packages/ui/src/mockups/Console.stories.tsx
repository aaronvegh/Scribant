/**
 * The Phase 4 mockup of the admin console (plan step 2, decisions 0093 and 0162; spec 10.1), for
 * Aaron to approve before step 10 builds it. The console is an app of its own in the bar, shown
 * only to Owners, Admins and Auditors: its areas down the side, what an area lists, and what is
 * chosen; Policies and Health are one page each. Aaron approved the frame with People, Devices and
 * Health on 2026-12-04. The whole window from the real shell, with the console's first-draft
 * parts. An invented org, at Chat's fixed time.
 */

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, within } from "storybook/test";

import { AuditDetail, AuditList } from "../console/Audit.tsx";
import { ConsoleLayout, ConsoleNav, areaName } from "../console/Console.tsx";
import { DeviceDetail, DevicesList, type DevicesShown } from "../console/Devices.tsx";
import { EmergencyDetail, EmergencyList } from "../console/Emergency.tsx";
import { adminDevices, adminPeople, adminSpaces, auditEvents, chain, domains, health, policies, requests, withAdminPeople } from "../console/fixtures.tsx";
import { HealthPage } from "../console/Health.tsx";
import { MailDomainDetail, MailDomainsList } from "../console/MailDomains.tsx";
import { PeopleList, PersonDetail, type PeopleShown } from "../console/People.tsx";
import { PoliciesPage } from "../console/Policies.tsx";
import { SpaceDetail, SpacesList } from "../console/Spaces.tsx";
import { areasFor, type ConsoleArea, type ConsoleRole } from "../console/types.ts";
import { useStrings } from "../l10n/Strings.tsx";
import type { Device } from "../shell/types.ts";
import { MockWindow, sized, usePhoneScreens, type PhoneScreen } from "./fixtures.tsx";

/** What waits in each area of the sample org. */
const waiting: Partial<Record<ConsoleArea, number>> = { devices: 1, "mail-domains": 1, emergency: 1, health: 2 };

/** What an area starts with chosen. */
const FIRST: Partial<Record<ConsoleArea, string>> = { people: adminPeople[0]?.id ?? "", devices: "d10", spaces: "s1", "mail-domains": "m2", audit: "a3", emergency: "r1" };

function ConsoleWindow({
  start,
  chosen: startChosen,
  role = "owner",
  device = "mac",
  platform,
  screen = "chosen",
}: {
  readonly start: ConsoleArea;
  readonly chosen?: string;
  readonly role?: ConsoleRole;
  readonly device?: Device;
  readonly platform?: Device;
  readonly screen?: PhoneScreen;
}): ReactNode {
  const t = useStrings();
  const [area, setArea] = useState<ConsoleArea>(start);
  const [chosen, setChosen] = useState<string | null>(startChosen ?? FIRST[start] ?? null);
  const [peopleShown, setPeopleShown] = useState<PeopleShown>("people");
  const [devicesShown, setDevicesShown] = useState<DevicesShown>("all");
  const [archived, setArchived] = useState(false);
  const [search, setSearch] = useState("");
  const title = areaName(t, area);
  const screens = usePhoneScreens(device, screen, t("console-nav"), title, { listTitled: true });
  const choose = (id: string): void => {
    setChosen(id);
    screens.toChosen();
  };
  const nav = (
    <ConsoleNav
      org="Northwind"
      role={role}
      areas={areasFor(role)}
      area={area}
      waiting={role === "auditor" ? {} : waiting}
      onSelect={(to) => {
        setArea(to);
        setChosen(FIRST[to] ?? null);
        setSearch("");
        screens.toList();
      }}
    />
  );
  let list: ReactNode | undefined;
  let detail: ReactNode = null;
  switch (area) {
    case "people": {
      const person = adminPeople.find((p) => p.id === chosen);
      list = <PeopleList people={adminPeople} shown={peopleShown} onShown={setPeopleShown} search={search} onSearch={setSearch} selected={chosen} onSelect={(p) => choose(p.id)} onInvite={fn()} />;
      detail =
        person === undefined ? null : (
          <PersonDetail
            person={person}
            devices={adminDevices.filter((d) => d.person === person.id && d.state !== "revoked")}
            on={{ onRole: fn(), onGroups: fn(), onRecover: fn(), onDisable: fn(), onOffboard: fn(), onRevoke: fn() }}
          />
        );
      break;
    }
    case "devices": {
      const found = adminDevices.find((d) => d.id === chosen);
      const owner = adminPeople.find((p) => p.id === found?.person);
      list = <DevicesList people={adminPeople} devices={adminDevices} shown={devicesShown} onShown={setDevicesShown} selected={chosen} onSelect={(d) => choose(d.id)} />;
      detail = found === undefined || owner === undefined ? null : <DeviceDetail device={found} owner={owner} onApprove={fn()} onRevoke={fn()} onWipe={fn()} />;
      break;
    }
    case "spaces": {
      const found = adminSpaces.find((s) => s.id === chosen);
      list = <SpacesList spaces={adminSpaces} archived={archived} onArchived={setArchived} selected={chosen} onSelect={(s) => choose(s.id)} onCreate={fn()} />;
      detail = found === undefined ? null : <SpaceDetail space={found} onManagers={fn()} onRename={fn()} onArchive={fn()} />;
      break;
    }
    case "policies":
      detail = <PoliciesPage policies={policies} onChange={fn()} />;
      break;
    case "mail-domains": {
      const found = domains.find((d) => d.id === chosen);
      list = <MailDomainsList domains={domains} selected={chosen} onSelect={(d) => choose(d.id)} onAdd={fn()} />;
      detail = found === undefined ? null : <MailDomainDetail domain={found} onCheck={fn()} onCopy={fn()} onRotate={fn()} onClear={fn()} onRemove={fn()} />;
      break;
    }
    case "audit": {
      const found = auditEvents.find((e) => e.id === chosen);
      list = <AuditList events={auditEvents} chain={chain} search={search} onSearch={setSearch} selected={chosen} onSelect={(e) => choose(e.id)} onCheck={fn()} onExport={fn()} />;
      detail = found === undefined ? null : <AuditDetail event={found} />;
      break;
    }
    case "emergency": {
      const found = requests.find((r) => r.id === chosen);
      list = <EmergencyList requests={requests} selected={chosen} onSelect={(r) => choose(r.id)} onRequest={fn()} />;
      detail = found === undefined ? null : <EmergencyDetail request={found} mayApprove onApprove={fn()} onRefuse={fn()} onEnd={fn()} onAudit={fn()} />;
      break;
    }
    case "health":
      detail = <HealthPage health={health} onUpgradeHelp={fn()} onBackUp={fn()} onBackupSettings={fn()} onRunAgain={fn()} />;
      break;
  }
  const view = <ConsoleLayout nav={nav} {...(list === undefined ? {} : { list })} detail={detail} reading={screens.reading} phone={screens.phone} />;
  return <MockWindow device={device} {...(platform === undefined ? {} : { platform })} admin open="admin" view={{ title, navigator: nav, ownBar: true, content: view }} />;
}

const meta = {
  title: "Mockups/Console",
  decorators: [withAdminPeople],
  parameters: { frame: false, largeText: false, sizeClasses: ["mac"], everyMode: true },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** People: everyone in the org, with Sam, the Owner, chosen: role, groups, devices and their account. */
export const People: Story = {
  render: () => <ConsoleWindow start="people" />,
  play: async ({ canvas }) => {
    const detail = canvas.getByRole("region", { name: "Sam Ortiz" });
    await expect(within(detail).getByText("3 devices")).toBeInTheDocument();
    await expect(canvas.getByRole("radio", { name: "Invited (1)" })).toBeInTheDocument();
  },
};

/** Devices, grouped by person, with Omar's new iPhone waiting for approval. */
export const Devices: Story = {
  render: () => <ConsoleWindow start="devices" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("This device is waiting for approval.")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Approve" })).toBeInTheDocument();
  },
};

/** Spaces, with Platform chosen: its Managers, who may see it, its size and activity, and archiving it. */
export const Spaces: Story = {
  render: () => <ConsoleWindow start="spaces" />,
  play: async ({ canvas }) => {
    const detail = canvas.getByRole("region", { name: "Platform" });
    await expect(within(detail).getByText("You see a space’s names, sizes and activity, not what is in it.")).toBeInTheDocument();
  },
};

/** Policies, grouped, with one less safe than its default and who changed it. */
export const Policies: Story = {
  render: () => <ConsoleWindow start="policies" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Less safe than the default.")).toBeInTheDocument();
    await expect(canvas.getByRole("switch", { name: "Emergency access needs a second approver" })).toBeChecked();
  },
};

/** Mail domains, with a new domain whose SPF record is wrong and DKIM record missing. */
export const MailDomains: Story = {
  render: () => <ConsoleWindow start="mail-domains" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Mail cannot be sent from this domain yet.")).toBeInTheDocument();
    await expect(canvas.getByText("DNS has no such record.")).toBeInTheDocument();
  },
};

/** A verified domain: its records passing, its addresses, what quarantine holds and an address that keeps bouncing. */
export const MailDomainVerified: Story = {
  render: () => <ConsoleWindow start="mail-domains" chosen="m1" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("5 messages in quarantine")).toBeInTheDocument();
  },
};

/** Audit, its chain checked, with a read under emergency access chosen. */
export const Audit: Story = {
  render: () => <ConsoleWindow start="audit" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText(/^Unbroken: 48,213 rows/)).toBeInTheDocument();
  },
};

/** What an Auditor sees: the audit log alone. */
export const AuditAsAuditor: Story = {
  render: () => <ConsoleWindow start="audit" role="auditor" chosen="a7" />,
  parameters: { everyMode: false },
  play: async ({ canvas }) => {
    await expect(canvas.queryByRole("option", { name: "People" })).not.toBeInTheDocument();
  },
};

/** Emergency access: Maya's request waits for a second approver; Sam's is open now. */
export const EmergencyAccess: Story = {
  render: () => <ConsoleWindow start="emergency" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("This request needs a second approver.")).toBeInTheDocument();
  },
};

/** Health: a release waiting and a stopped job first, then what is working. */
export const Health: Story = {
  render: () => <ConsoleWindow start="health" />,
  play: async ({ canvas }) => {
    await expect(canvas.getByText("2 things need looking at.")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Run again" })).toBeInTheDocument();
  },
};

/** On the iPad held sideways, People with its three panes. */
export const PeopleOnIpad: Story = {
  render: () => <ConsoleWindow start="people" chosen={adminPeople[1]?.id ?? ""} device="ipad" />,
  parameters: sized("ipad-landscape"),
};

/** On the iPad upright, Policies beside the areas. */
export const PoliciesOnIpad: Story = {
  render: () => <ConsoleWindow start="policies" device="ipad" />,
  parameters: sized("ipad"),
};

/** On the iPhone, the console's areas, as the first of its screens. */
export const AreasOnIphone: Story = {
  render: () => <ConsoleWindow start="people" device="iphone" screen="places" />,
  parameters: sized("iphone"),
};

/** On the iPhone, the devices, as the second screen. */
export const DevicesOnIphone: Story = {
  render: () => <ConsoleWindow start="devices" device="iphone" screen="list" />,
  parameters: sized("iphone"),
};

/** On the iPhone, a device waiting, as the third screen. */
export const DeviceOnIphone: Story = {
  render: () => <ConsoleWindow start="devices" device="iphone" screen="chosen" />,
  parameters: sized("iphone"),
};

/** On the iPhone, a domain's records. */
export const MailDomainOnIphone: Story = {
  render: () => <ConsoleWindow start="mail-domains" device="iphone" screen="chosen" />,
  parameters: sized("iphone"),
};

/** On the iPhone, Health as one screen. */
export const HealthOnIphone: Story = {
  render: () => <ConsoleWindow start="health" device="iphone" screen="list" />,
  parameters: sized("iphone"),
};
