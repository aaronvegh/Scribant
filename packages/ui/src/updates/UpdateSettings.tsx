/**
 * The Updates settings (spec 9.5, decision 0050): this build's version, the release channel, and
 * what the updater is doing. Scribant checks every six hours, downloads a newer release in the
 * background and installs it when it quits; here the person can choose a channel, check now,
 * or restart to install at once. The app shows it in the Settings window (decision 0047).
 *
 * The component only shows what it is given and says what was asked; the app's updater does
 * the work. A build that does not update itself, such as one made on a developer's Mac, says so,
 * with its choices disabled.
 */

import type { ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { msg, type Message } from "../l10n/strings.ts";
import { ProgressBar, Spinner } from "../progress/Progress.tsx";
import { Radio, RadioGroup } from "../radio/RadioGroup.tsx";

import "./updates.css";

/** A release channel (spec 9.5). */
export type UpdateChannel = "stable" | "beta" | "nightly";

/** What the updater is doing, as the app's `updates` event says. */
export type UpdateStatus =
  | { readonly kind: "idle" }
  | { readonly kind: "checking" }
  | { readonly kind: "upToDate" }
  | { readonly kind: "downloading"; readonly received: number; readonly total: number | null }
  | { readonly kind: "preparing" }
  | { readonly kind: "ready"; readonly version: string }
  | { readonly kind: "installing" }
  | { readonly kind: "failed" };

export interface UpdateSettingsProps {
  /** Whether this build updates itself. */
  readonly available: boolean;
  /** This build's version and number. */
  readonly version: string;
  readonly build: string;
  readonly channel: UpdateChannel;
  readonly status: UpdateStatus;
  /** When the updater last checked, in milliseconds since 1970, if ever. */
  readonly lastChecked: number | null;
  readonly onChannelChange: (channel: UpdateChannel) => void;
  readonly onCheck: () => void;
  readonly onRestart: () => void;
}

const CHANNELS: readonly { readonly id: UpdateChannel; readonly name: Message; readonly description: Message }[] = [
  { id: "stable", name: msg("updates-stable"), description: msg("updates-stable-description") },
  { id: "beta", name: msg("updates-beta"), description: msg("updates-beta-description") },
  { id: "nightly", name: msg("updates-nightly"), description: msg("updates-nightly-description") },
];

/** Whether the updater is busy, so a check now would do nothing. */
function busy(status: UpdateStatus): boolean {
  return ["checking", "downloading", "preparing", "installing"].includes(status.kind);
}

export function UpdateSettings({
  available,
  version,
  build,
  channel,
  status,
  lastChecked,
  onChannelChange,
  onCheck,
  onRestart,
}: UpdateSettingsProps): ReactNode {
  const t = useStrings();

  return (
    <div className="cl-updates">
      <div className="cl-updates-row">
        <span>{t("updates-version")}</span>
        <span className="cl-updates-version">
          {t("updates-version-build", { version, build })}
        </span>
      </div>

      {!available && <p className="cl-updates-note">{t("updates-unavailable")}</p>}

      <RadioGroup
        label={t("updates-channel")}
        value={channel}
        isDisabled={!available}
        onChange={(id) => {
          const chosen = CHANNELS.find((c) => c.id === id);
          if (chosen !== undefined) {
            onChannelChange(chosen.id);
          }
        }}
      >
        {CHANNELS.map((c) => (
          <Radio key={c.id} value={c.id} description={t(c.description)}>
            {t(c.name)}
          </Radio>
        ))}
      </RadioGroup>

      {available && (
        <div className="cl-updates-status">
          <div role="status" className="cl-updates-now">
            <Status status={status} lastChecked={lastChecked} />
          </div>
          <div className="cl-updates-actions">
            {status.kind === "ready" ? (
              <Button variant="primary" onPress={onRestart}>
                {t("updates-restart")}
              </Button>
            ) : (
              <Button isDisabled={busy(status)} onPress={onCheck}>
                {t("updates-check")}
              </Button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function Status({ status, lastChecked }: { status: UpdateStatus; lastChecked: number | null }): ReactNode {
  const t = useStrings();
  const checked =
    lastChecked === null ? null : (
      <span className="cl-updates-description">{t("updates-last-checked", { when: new Date(lastChecked) })}</span>
    );
  switch (status.kind) {
    case "idle":
      return (
        <>
          <span>{t("updates-automatic")}</span>
          {checked}
        </>
      );
    case "checking":
      return (
        <span className="cl-updates-busy">
          <Spinner aria-label={t("updates-checking")} />
          <span aria-hidden="true">{t("updates-checking")}</span>
        </span>
      );
    case "upToDate":
      return (
        <>
          <span>{t("updates-up-to-date")}</span>
          {checked}
        </>
      );
    case "downloading":
      return status.total === null || status.total <= 0 ? (
        <ProgressBar label={t("updates-downloading")} isIndeterminate />
      ) : (
        <ProgressBar
          label={t("updates-downloading")}
          value={Math.min(status.received, status.total)}
          maxValue={status.total}
        />
      );
    case "preparing":
      return <ProgressBar label={t("updates-preparing")} isIndeterminate />;
    case "ready":
      return (
        <>
          <span>{t("updates-ready", { version: status.version })}</span>
          <span className="cl-updates-description">{t("updates-ready-on-quit")}</span>
        </>
      );
    case "installing":
      return <ProgressBar label={t("updates-installing")} isIndeterminate />;
    case "failed":
      return (
        <>
          <span>{t("updates-failed")}</span>
          {checked}
        </>
      );
  }
}
