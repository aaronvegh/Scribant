import { useState, type FormEvent, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { AccountView, OrgPreview } from "@scribant/bridge";
import { Button, Checkbox, Localized, TextField, useStrings, type Message } from "@scribant/ui";
import { msg } from "@scribant/ui/strings";

import { describe, refusedCode } from "./errors.ts";

/** The fingerprint as people compare it: groups of four. */
export function grouped(fingerprint: string): string {
  return fingerprint.match(/.{1,4}/g)?.join(" ") ?? fingerprint;
}

interface Props {
  readonly onEnrolled: (account: AccountView) => void;
  /** Given when the person already has an org, and so can step back out. */
  readonly onCancel?: () => void;
}

/**
 * Enrolling this device (spec 5.2, 5.3): find the org, check its key fingerprint against the
 * one the admin gave, then enrol with the invitation's code. On first run it fills the window;
 * to add an org it sits in a sheet.
 */
export function Enrol({ onEnrolled, onCancel }: Props): ReactNode {
  const t = useStrings();
  const [address, setAddress] = useState("");
  const [certificate, setCertificate] = useState("");
  const [ownAuthority, setOwnAuthority] = useState(false);
  const [org, setOrg] = useState<OrgPreview | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [code, setCode] = useState("");
  const [deviceName, setDeviceName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<Message | null>(null);

  const certificates = ownAuthority && certificate.trim() !== "" ? [certificate] : [];

  const lookUp = (event: FormEvent): void => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    bridge
      .preview(address.trim(), certificates)
      .then((found) => {
        setOrg(found);
        setConfirmed(false);
      })
      .catch((e: unknown) => setError(describe(e)))
      .finally(() => setBusy(false));
  };

  const enrol = (event: FormEvent): void => {
    event.preventDefault();
    if (org === null) {
      return;
    }
    setBusy(true);
    setError(null);
    bridge
      .enrol({ address: address.trim(), fingerprint: org.fingerprint, code: code.trim(), deviceName: deviceName.trim(), certificates })
      .then(onEnrolled)
      // The server says no more than that the code was refused, so as not to tell a guesser
      // which codes exist; the person is told what that can mean.
      .catch((e: unknown) => setError(refusedCode(e) ? msg("enrol-code-refused") : describe(e)))
      .finally(() => setBusy(false));
  };

  return (
    <div className="enrol">
      <p className="enrol-lead">{t("enrol-lead")}</p>

      {org === null ? (
        <form onSubmit={lookUp} className="enrol-form">
          <TextField
            label={t("enrol-address")}
            value={address}
            onChange={setAddress}
            placeholder={t("enrol-address-example")}
            autoComplete="off"
            spellCheck="false"
            isRequired
            autoFocus
          />
          <Checkbox isSelected={ownAuthority} onChange={setOwnAuthority}>
            {t("enrol-own-authority")}
          </Checkbox>
          {ownAuthority && (
            <TextField
              label={t("enrol-certificate")}
              multiline
              rows={5}
              value={certificate}
              onChange={setCertificate}
              // strings: the PEM header, part of the format and the same in every language
              placeholder="-----BEGIN CERTIFICATE-----"
              spellCheck="false"
            />
          )}
          <div className="enrol-actions">
            {onCancel !== undefined && (
              <Button variant="quiet" onPress={onCancel}>
                {t("enrol-cancel")}
              </Button>
            )}
            <Button variant="primary" type="submit" isDisabled={busy || address.trim() === ""}>
              {t("enrol-find")}
            </Button>
          </div>
        </form>
      ) : (
        <form onSubmit={enrol} className="enrol-form">
          <div className="enrol-org">
            <Localized id="enrol-found" vars={{ org: org.name, host: org.host }} elems={{ strong: <strong /> }}>
              <p />
            </Localized>
            <p className="enrol-muted">{t("enrol-fingerprint-is")}</p>
            <p className="enrol-fingerprint">{grouped(org.fingerprint)}</p>
            <Checkbox isSelected={confirmed} onChange={setConfirmed}>
              {t("enrol-fingerprint-matches")}
            </Checkbox>
          </div>
          <TextField label={t("enrol-code")} value={code} onChange={setCode} autoComplete="off" spellCheck="false" isRequired />
          <TextField
            label={t("enrol-device-name")}
            value={deviceName}
            onChange={setDeviceName}
            placeholder={t("enrol-device-example")}
            isRequired
          />
          <div className="enrol-actions">
            <Button variant="quiet" onPress={() => setOrg(null)}>
              {t("enrol-back")}
            </Button>
            <Button
              variant="primary"
              type="submit"
              isDisabled={busy || !confirmed || code.trim() === "" || deviceName.trim() === ""}
            >
              {t("enrol-join", { org: org.name })}
            </Button>
          </div>
        </form>
      )}

      {error !== null && (
        <p className="enrol-error" role="alert">
          {t(error)}
        </p>
      )}
    </div>
  );
}
