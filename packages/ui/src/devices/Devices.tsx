/**
 * Adding a device from one the person already has (spec 5.3, 10.3; decisions 0120, 0136). The
 * device the person has shows a code, which works once and for ten minutes; the new one scans
 * it with its camera, or the person types its words, and joins.
 *
 * On the Mac, Settings, Devices lists the devices and shows the code beside them. Under touch
 * (decision 0132) Settings is a sheet of the system's (0129): Devices is a list as iOS draws
 * one, and the code a screen of its own, pushed in the sheet. A new iPhone or iPad starts on
 * Join, which scans a code or takes its words by hand, and confirms the org before it joins.
 *
 * The code is drawn from its modules, which the core works out: this only draws them.
 */

import type { GlyphColor } from "@scribant/tokens";
import { Building2, Camera, Check, Laptop, QrCode as QrSymbol, Smartphone, Tablet, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { Checkbox } from "../checkbox/Checkbox.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Select } from "../select/Select.tsx";
import { Mark } from "../shell/Mark.tsx";
import { AppGlyph } from "../glyph/AppGlyph.tsx";
import { useStrings, type Translate } from "../l10n/Strings.tsx";
import { Switch } from "../switch/Switch.tsx";
import { TextField } from "../text-field/TextField.tsx";

import "./devices.css";

export interface QrCodeProps {
  /** The code's modules, row by row: true is dark. */
  readonly modules: readonly (readonly boolean[])[];
  /** What the code is for, for assistive technology. */
  readonly label: string;
}

/** A QR code, dark on light in every theme so that a camera reads it, with the quiet zone it needs. */
export function QrCode({ modules, label }: QrCodeProps): ReactNode {
  const size = modules.length;
  const quiet = 4;
  return (
    <svg className="cl-qr" role="img" aria-label={label} viewBox={`0 0 ${size + quiet * 2} ${size + quiet * 2}`} shapeRendering="crispEdges">
      <rect className="cl-qr-plate" width="100%" height="100%" />
      <g className="cl-qr-modules">{modules.map((row, y) => row.map((dark, x) => (dark ? <rect key={`${x}-${y}`} x={x + quiet} y={y + quiet} width="1" height="1" /> : null)))}</g>
    </svg>
  );
}

export type DeviceKind = "mac" | "iphone" | "ipad";

export interface Device {
  readonly id: string;
  readonly name: string;
  readonly kind: DeviceKind;
  /** When it last connected, in words. */
  readonly lastUsed: string;
  /** Whether it is the device this is shown on. */
  readonly current: boolean;
}

/** What the other device needs: shown as a code, and as words to type where there is no camera. */
export interface DeviceOffer {
  readonly modules: readonly (readonly boolean[])[];
  readonly address: string;
  readonly code: string;
  /** The org key's fingerprint, grouped for people to read. */
  readonly fingerprint: string;
  /** How long the code is good for. */
  readonly minutes: number;
}

const icons: Record<DeviceKind, LucideIcon> = { mac: Laptop, iphone: Smartphone, ipad: Tablet };

/** What went wrong, read out as it appears. */
function Failure({ text }: { readonly text: string | null | undefined }): ReactNode {
  return text === null || text === undefined ? null : (
    <p className="cl-join-failure" role="alert">
      {text}
    </p>
  );
}

/** One of the person's orgs, whose devices are shown. */
export interface DevicesOrg {
  readonly id: string;
  readonly name: string;
}

export interface DeviceListProps {
  readonly devices: readonly Device[];
  readonly onAdd: () => void;
  readonly onSignOut: (device: Device) => void;
}

/** The person's devices, each signed out of from here, and adding another. */
export function DeviceList({ devices, onAdd, onSignOut }: DeviceListProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-devices-group">
      <ul className="cl-devices-list" aria-label={t("devices-yours")}>
        {devices.map((device) => {
          const Icon = icons[device.kind];
          return (
            <li key={device.id} className="cl-devices-row">
              <Icon className="cl-devices-icon" aria-hidden="true" focusable="false" />
              <div className="cl-devices-about">
                <span className="cl-devices-name">{device.name}</span>
                <span className="cl-devices-used">{device.current ? t("devices-this") : device.lastUsed}</span>
              </div>
              {!device.current && (
                <Button variant="quiet" onPress={() => onSignOut(device)}>
                  {t("devices-sign-out")}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      <div className="cl-devices-add">
        <Button variant="quiet" icon={QrSymbol} onPress={onAdd}>
          {t("devices-add")}
        </Button>
      </div>
      <p className="cl-devices-note">{t("devices-note")}</p>
    </div>
  );
}

export interface OfferCodeProps {
  readonly offer: DeviceOffer;
  /** Where the page draws its own Done: on the Mac. Under touch the system's bar has it. */
  readonly onDone?: () => void;
}

/** The code for the new device to scan, how long it lasts, and the same in words to type. */
export function OfferCode({ offer, onDone }: OfferCodeProps): ReactNode {
  const t = useStrings();
  return (
    <section className="cl-devices-offer" aria-label={t("devices-add-title")}>
      <QrCode modules={offer.modules} label={t("devices-code-label")} />
      <div className="cl-devices-how">
        <h2 className="cl-devices-heading">{t("devices-add-title")}</h2>
        <p className="cl-devices-lead">{t("devices-add-lead")}</p>
        <p className="cl-devices-muted">{t("devices-add-expires", { minutes: offer.minutes })}</p>
        <h3 className="cl-devices-subheading">{t("devices-add-words")}</h3>
        <dl className="cl-devices-words">
          <div className="cl-devices-word">
            <dt>{t("devices-add-address")}</dt>
            <dd>{offer.address}</dd>
          </div>
          <div className="cl-devices-word">
            <dt>{t("devices-add-code")}</dt>
            <dd className="cl-devices-code">{offer.code}</dd>
          </div>
          <div className="cl-devices-word">
            <dt>{t("devices-add-fingerprint")}</dt>
            <dd className="cl-devices-fingerprint">{offer.fingerprint}</dd>
          </div>
        </dl>
        {onDone !== undefined && (
          <div>
            <Button onPress={onDone}>{t("devices-add-done")}</Button>
          </div>
        )}
      </div>
    </section>
  );
}

export interface DevicesSettingsProps {
  /** With more than one, which org's devices: each enrols in each org apart (spec 5.3). */
  readonly orgs?: readonly DevicesOrg[];
  readonly org?: string | undefined;
  readonly onOrg?: ((org: string) => void) | undefined;
  readonly devices: readonly Device[];
  /** The code on offer, once the person has asked to add a device. */
  readonly offer: DeviceOffer | null;
  readonly onAdd: () => void;
  readonly onDone: () => void;
  readonly onSignOut: (device: Device) => void;
}

/** Settings, Devices on the Mac: the person's devices, and the code beside them once asked for. */
export function DevicesSettings({ orgs = [], org, onOrg, devices, offer, onAdd, onDone, onSignOut }: DevicesSettingsProps): ReactNode {
  return (
    <div className="cl-devices">
      <OrgChoice orgs={orgs} org={org} onOrg={onOrg} />
      <DeviceList devices={devices} onAdd={onAdd} onSignOut={onSignOut} />
      {offer !== null && <OfferCode offer={offer} onDone={onDone} />}
    </div>
  );
}

export interface OrgChoiceProps {
  readonly orgs: readonly DevicesOrg[];
  readonly org: string | undefined;
  readonly onOrg: ((org: string) => void) | undefined;
}

/** Which org's devices, where there is more than one. */
export function OrgChoice({ orgs, org, onOrg }: OrgChoiceProps): ReactNode {
  const t = useStrings();
  if (orgs.length < 2 || org === undefined || onOrg === undefined) return null;
  return (
    <div className="cl-devices-org">
      <Select label={t("devices-org")} selectedKey={org} onSelectionChange={(key) => key !== null && onOrg(String(key))}>
        {orgs.map((o) => (
          <Option key={o.id} id={o.id}>
            {o.name}
          </Option>
        ))}
      </Select>
    </div>
  );
}

export interface JoinStartProps {
  readonly onScan: () => void;
  readonly onByHand: () => void;
  /** Why the camera could not be used, or what else went wrong. */
  readonly failure?: string | null;
}

/**
 * A new iPhone or iPad's first screen: what joining takes, then scanning a code, which asks for
 * the camera only once the person chooses it, or typing the words.
 */
export function JoinStart({ onScan, onByHand, failure }: JoinStartProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-join">
      <div className="cl-join-intro">
        <Mark className="cl-join-mark" />
        <h1 className="cl-join-title">{t("join-title")}</h1>
        <p className="cl-join-lead">{t("join-lead")}</p>
      </div>
      <ol className="cl-join-ways">
        <li>{t("join-way-device")}</li>
        <li>{t("join-way-invitation")}</li>
      </ol>
      <Failure text={failure} />
      <div className="cl-join-actions">
        <Button variant="primary" icon={Camera} onPress={onScan}>
          {t("join-scan")}
        </Button>
        <Button variant="quiet" onPress={onByHand}>
          {t("scan-by-hand")}
        </Button>
      </div>
    </div>
  );
}

/** The words over the system's camera as it scans (decision 0136): its title, where to hold the code, and the way out to the details by hand. */
export function scanWords(t: Translate): { readonly title: string; readonly hint: string; readonly byHand: string } {
  return { title: t("scan-title"), hint: t("scan-lead"), byHand: t("scan-by-hand") };
}

export interface ScanCodeProps {
  /** The camera's picture, which the system draws; without one, the frame alone. */
  readonly camera?: ReactNode;
  readonly onByHand: () => void;
}

/** The new device's camera, pointed at the code the other shows. */
export function ScanCode({ camera, onByHand }: ScanCodeProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-scan">
      <div className="cl-scan-view" role="img" aria-label={t("scan-camera")}>
        {camera ?? <Camera className="cl-scan-camera" aria-hidden="true" focusable="false" />}
        <span className="cl-scan-frame" aria-hidden="true" />
      </div>
      <div className="cl-scan-panel">
        <h1 className="cl-scan-title">{t("scan-title")}</h1>
        <p className="cl-scan-lead">{t("scan-lead")}</p>
        <Button variant="quiet" onPress={onByHand}>
          {t("scan-by-hand")}
        </Button>
      </div>
    </div>
  );
}

export interface EnterDetailsProps {
  readonly address: string;
  readonly code: string;
  readonly onAddress: (address: string) => void;
  readonly onCode: (code: string) => void;
  readonly onContinue: () => void;
  /** Back to the camera, where there is one. */
  readonly onScan?: (() => void) | undefined;
  /** While the org is being looked up. */
  readonly busy?: boolean;
  readonly failure?: string | null;
  /** For an org that runs its own certificate authority: whether it does, and its certificate. */
  readonly ownAuthority?: boolean;
  readonly onOwnAuthority?: (own: boolean) => void;
  readonly certificate?: string;
  readonly onCertificate?: (pem: string) => void;
}

/** The words of a code, typed where no camera will do: the org's address and the code. */
export function EnterDetails({
  address,
  code,
  onAddress,
  onCode,
  onContinue,
  onScan,
  busy = false,
  failure,
  ownAuthority = false,
  onOwnAuthority,
  certificate = "",
  onCertificate,
}: EnterDetailsProps): ReactNode {
  const t = useStrings();
  return (
    <form
      className="cl-join-form"
      onSubmit={(event) => {
        event.preventDefault();
        onContinue();
      }}
    >
      <div className="cl-join-intro">
        <h1 className="cl-join-title">{t("details-title")}</h1>
        <p className="cl-join-lead">{t("details-lead")}</p>
      </div>
      <div className="cl-join-fields">
        <TextField label={t("devices-add-address")} value={address} onChange={onAddress} placeholder={t("details-address-placeholder")} autoComplete="url" inputMode="url" />
        <TextField label={t("devices-add-code")} value={code} onChange={onCode} placeholder={t("details-code-placeholder")} autoComplete="one-time-code" />
        {onOwnAuthority !== undefined && (
          <Checkbox isSelected={ownAuthority} onChange={onOwnAuthority}>
            {t("details-own-authority")}
          </Checkbox>
        )}
        {ownAuthority && onCertificate !== undefined && (
          <TextField
            label={t("details-certificate")}
            multiline
            rows={5}
            value={certificate}
            onChange={onCertificate}
            // strings: the PEM header, part of the format and the same in every language
            placeholder="-----BEGIN CERTIFICATE-----"
            spellCheck="false"
          />
        )}
      </div>
      <Failure text={failure} />
      <div className="cl-join-actions">
        <Button variant="primary" type="submit" isDisabled={busy || address.trim() === "" || code.trim() === ""}>
          {t("details-continue")}
        </Button>
        {onScan !== undefined && (
          <Button variant="quiet" icon={Camera} onPress={onScan}>
            {t("details-scan")}
          </Button>
        )}
      </div>
    </form>
  );
}

/** The org a code is for, as its server describes it. */
export interface JoiningOrg {
  readonly name: string;
  readonly color: GlyphColor;
  readonly address: string;
  /** The org key's fingerprint, grouped for people to read. */
  readonly fingerprint: string;
}

export interface JoinOrgProps {
  readonly org: JoiningOrg;
  /**
   * Whether the fingerprint came with the code, from a scanned code or an invitation's link, and
   * the server's key was found to match it; if not, the person compares it by eye.
   */
  readonly verified: boolean;
  /** Typed by hand: whether the person has said the fingerprint matches the one they were given. */
  readonly matches: boolean;
  readonly onMatches: (matches: boolean) => void;
  readonly deviceName: string;
  readonly onDeviceName: (name: string) => void;
  readonly onJoin: () => void;
  /** Back to where the code came from: it was not this org, or not this code. */
  readonly onBack?: () => void;
  /** While this device joins. */
  readonly busy?: boolean;
  readonly failure?: string | null;
}

/** The org the code joins, confirmed before this device joins it, and the name it goes by there. */
export function JoinOrg({ org, verified, matches, onMatches, deviceName, onDeviceName, onJoin, onBack, busy = false, failure }: JoinOrgProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-join">
      <div className="cl-join-intro">
        <AppGlyph icon={Building2} color={org.color} size="large" />
        <h1 className="cl-join-title">{t("join-org-title", { org: org.name })}</h1>
        <p className="cl-join-lead">{org.address}</p>
      </div>
      <div className="cl-join-key" data-verified={verified || undefined}>
        {verified ? (
          <p className="cl-join-verified">
            <Check className="cl-join-check" aria-hidden="true" focusable="false" />
            {t("join-key-verified")}
          </p>
        ) : (
          <>
            <p className="cl-join-key-lead">{t("join-key-compare")}</p>
            <p className="cl-devices-fingerprint">{org.fingerprint}</p>
            <Switch isSelected={matches} onChange={onMatches}>
              {t("join-key-matches")}
            </Switch>
          </>
        )}
      </div>
      <div className="cl-join-fields">
        <TextField label={t("join-device-name")} description={t("join-device-name-help")} value={deviceName} onChange={onDeviceName} />
      </div>
      <Failure text={failure} />
      <div className="cl-join-actions">
        <Button variant="primary" onPress={onJoin} isDisabled={busy || (!verified && !matches) || deviceName.trim() === ""}>
          {t("join-org", { org: org.name })}
        </Button>
        {onBack !== undefined && (
          <Button variant="quiet" onPress={onBack}>
            {t("join-back")}
          </Button>
        )}
      </div>
    </div>
  );
}
