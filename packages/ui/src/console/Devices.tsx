/**
 * The console's Devices (spec 10.1, 5.3): every device, grouped by person, with its platform,
 * where its key lives and when it last connected; and the device chosen, to approve, revoke or
 * wipe. A device waiting for approval, when the policy asks for it (10.2), is listed first.
 */

import { Check, CircleAlert, Laptop, type LucideIcon, Smartphone, Tablet, Terminal, Trash2, Unplug } from "lucide-react";
import type { ReactNode } from "react";
import { Header, ListBox, ListBoxItem, ListBoxSection } from "react-aria-components";

import { Badge } from "../badge/Badge.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { ConsoleListPane, Fact } from "./Console.tsx";
import type { AdminDevice, AdminPerson, DevicePlatform } from "./types.ts";

type Strings = ReturnType<typeof useStrings>;

const PLATFORM_ICONS: Record<DevicePlatform, LucideIcon> = { mac: Laptop, iphone: Smartphone, ipad: Tablet, cli: Terminal };

function platformName(t: Strings, platform: DevicePlatform): string {
  switch (platform) {
    case "mac":
      return t("console-platform-mac");
    case "iphone":
      return t("console-platform-iphone");
    case "ipad":
      return t("console-platform-ipad");
    case "cli":
      return t("console-platform-cli");
  }
}

/** When a device last connected, in words. */
function useSeen(): (device: AdminDevice) => string {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  return (device) => {
    if (device.state === "waiting") return t("console-device-waiting");
    if (device.state === "revoked") return t("console-device-revoked");
    return device.lastSeen === null ? t("console-never") : t("console-device-seen", { when: words.short(new Date(device.lastSeen)) });
  };
}

function DeviceLine({ device }: { readonly device: AdminDevice }): ReactNode {
  const t = useStrings();
  const seen = useSeen();
  const Icon = PLATFORM_ICONS[device.platform];
  return (
    <>
      <Icon className="cl-console-device-icon" aria-hidden="true" focusable="false" />
      <span className="cl-console-device-text">
        <span className="cl-console-device-name">{device.name}</span>
        <span className="cl-console-muted">
          {platformName(t, device.platform)} · {device.key === "software" ? t("console-key-software") : t("console-key-hardware")}
        </span>
      </span>
      <span className="cl-console-device-seen" data-waiting={device.state === "waiting" || undefined}>
        {seen(device)}
      </span>
    </>
  );
}

/** A person's devices, in their detail, each with a way to revoke it. */
export function DeviceRows({ devices, onRevoke }: { readonly devices: readonly AdminDevice[]; readonly onRevoke: (device: AdminDevice) => void }): ReactNode {
  const t = useStrings();
  return (
    <ul className="cl-console-devices">
      {devices.map((d) => (
        <li key={d.id} className="cl-console-device">
          <DeviceLine device={d} />
          {d.state === "active" && (
            <Button variant="quiet" icon={Unplug} aria-label={t("console-device-revoke-named", { name: d.name })} onPress={() => onRevoke(d)} />
          )}
        </li>
      ))}
    </ul>
  );
}

export type DevicesShown = "all" | "waiting" | "revoked";

export interface DevicesListProps {
  readonly people: readonly AdminPerson[];
  readonly devices: readonly AdminDevice[];
  readonly shown: DevicesShown;
  readonly onShown: (shown: DevicesShown) => void;
  readonly selected: string | null;
  readonly onSelect: (device: AdminDevice) => void;
}

/** Every device, grouped by person. */
export function DevicesList({ people, devices, shown, onShown, selected, onSelect }: DevicesListProps): ReactNode {
  const t = useStrings();
  const listed = devices.filter((d) => (shown === "all" ? d.state !== "revoked" : shown === "waiting" ? d.state === "waiting" : d.state === "revoked"));
  const waiting = devices.filter((d) => d.state === "waiting").length;
  const groups = people.map((p) => ({ person: p, devices: listed.filter((d) => d.person === p.id) })).filter((g) => g.devices.length > 0);
  // Whoever has a device waiting comes first.
  groups.sort((a, b) => Number(b.devices.some((d) => d.state === "waiting")) - Number(a.devices.some((d) => d.state === "waiting")));
  return (
    <ConsoleListPane
      title={t("console-area-devices")}
      tools={
        <SegmentedControl
          aria-label={t("console-devices-shown")}
          options={[
            { id: "all", label: t("console-devices-all") },
            { id: "waiting", label: t("console-devices-waiting", { count: waiting }) },
            { id: "revoked", label: t("console-devices-revoked") },
          ]}
          value={shown}
          onChange={(id) => onShown(id === "waiting" ? "waiting" : id === "revoked" ? "revoked" : "all")}
        />
      }
    >
      <ListBox
        className="cl-console-device-list"
        aria-label={t("console-area-devices")}
        selectionMode="single"
        selectedKeys={selected === null ? [] : [selected]}
        renderEmptyState={() => <p className="cl-console-empty">{t("console-devices-none")}</p>}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          const found = devices.find((d) => d.id === key);
          if (found !== undefined) onSelect(found);
        }}
      >
        {groups.map(({ person, devices: theirs }) => (
          <ListBoxSection key={person.id} id={person.id} className="cl-console-device-group">
            <Header className="cl-console-device-owner">{person.name}</Header>
            {theirs.map((d) => (
              <ListBoxItem key={d.id} id={d.id} textValue={d.name} className="cl-console-device cl-console-device-row">
                <DeviceLine device={d} />
              </ListBoxItem>
            ))}
          </ListBoxSection>
        ))}
      </ListBox>
    </ConsoleListPane>
  );
}

export interface DeviceDetailProps {
  readonly device: AdminDevice;
  readonly owner: AdminPerson;
  readonly onApprove: () => void;
  readonly onRevoke: () => void;
  readonly onWipe: () => void;
}

/** The device chosen: what it is, where its key lives, and approving, revoking or wiping it. */
export function DeviceDetail({ device, owner, onApprove, onRevoke, onWipe }: DeviceDetailProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  const seen = useSeen();
  const Icon = PLATFORM_ICONS[device.platform];
  return (
    <section className="cl-console-detail-pane" aria-label={device.name}>
      <div className="cl-console-detail-head">
        <Icon className="cl-console-detail-icon" aria-hidden="true" focusable="false" />
        <div className="cl-console-detail-names">
          <h2 className="cl-console-detail-title">{device.name}</h2>
          <span className="cl-console-muted">{t("console-device-of", { name: owner.name })}</span>
        </div>
        {device.key === "software" && <Badge>{t("console-key-software")}</Badge>}
      </div>
      {device.state === "waiting" && (
        <div className="cl-console-banner">
          <Banner tone="info" icon={CircleAlert} title={t("console-device-approve-title")}>
            {t("console-device-approve-body", { name: owner.name })}
          </Banner>
        </div>
      )}
      <dl className="cl-console-facts">
        <Fact label={t("console-device-platform")}>{platformName(t, device.platform)}</Fact>
        <Fact label={t("console-device-key")}>{device.key === "software" ? t("console-key-software-long") : t("console-key-hardware-long")}</Fact>
        <Fact label={t("console-device-app")}>{device.appVersion}</Fact>
        <Fact label={t("console-device-enrolled")}>{words.date(new Date(device.enrolled))}</Fact>
        <Fact label={t("console-device-last")}>{seen(device)}</Fact>
      </dl>
      <div className="cl-console-actions">
        {device.state === "waiting" && (
          <Button variant="primary" icon={Check} onPress={onApprove}>
            {t("console-device-approve")}
          </Button>
        )}
        {device.state !== "revoked" && (
          <Button variant="danger" icon={Unplug} onPress={onRevoke}>
            {device.state === "waiting" ? t("console-device-refuse") : t("console-device-revoke")}
          </Button>
        )}
        {device.state === "active" && (
          <Button variant="danger" icon={Trash2} onPress={onWipe}>
            {t("console-device-wipe")}
          </Button>
        )}
      </div>
      <p className="cl-console-note">{device.state === "active" ? t("console-device-wipe-note") : null}</p>
    </section>
  );
}
