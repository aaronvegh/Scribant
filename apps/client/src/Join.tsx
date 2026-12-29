import { useEffect, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { AccountView, EnrolmentLinkView, OrgPreview } from "@scribant/bridge";
import { EnterDetails, JoinOrg, JoinStart, orgColor, scanWords, useStrings, type Message } from "@scribant/ui";
import { msg } from "@scribant/ui/strings";

import { grouped } from "./Enrol.tsx";
import { describe, refusedCode } from "./errors.ts";

/** Where in joining the person is. */
type Step =
  | { readonly kind: "start" }
  | { readonly kind: "details" }
  /** The org found, with the code; `expected` is the fingerprint that came with the code. */
  | { readonly kind: "org"; readonly org: OrgPreview; readonly address: string; readonly code: string; readonly expected: string | null };

interface Props {
  /** The device this is, for the name it starts with and for whether it has a camera to scan with. */
  readonly device: "mac" | "iphone" | "ipad";
  /** A link opened from outside, or scanned: joining starts at its org. */
  readonly link?: EnrolmentLinkView | null;
  readonly onEnrolled: (account: AccountView) => void;
  /** Given where the person can step back out: the Mac's link, or an org added to others. */
  readonly onCancel?: (() => void) | undefined;
}

/**
 * Joining an org from a code (spec 5.3, decision 0136): on an iPhone or iPad, scanned with the
 * system's camera from another of the person's devices or typed by hand; anywhere, from an
 * invitation's link opened on this device. The org's key is checked against the one that came
 * with the code; typed by hand, the person compares it by eye. Then the device joins.
 */
export function Join({ device, link = null, onEnrolled, onCancel }: Props): ReactNode {
  const t = useStrings();
  const touch = device !== "mac";
  // A link starts at its details, filled in, while its org is found.
  const [step, setStep] = useState<Step>({ kind: touch && link === null ? "start" : "details" });
  const [address, setAddress] = useState(link?.address ?? "");
  const [code, setCode] = useState(link?.code ?? "");
  const [matches, setMatches] = useState(false);
  const [deviceName, setDeviceName] = useState(() =>
    device === "ipad" ? t("join-device-ipad") : device === "iphone" ? t("join-device-iphone") : t("join-device-mac"),
  );
  const [ownAuthority, setOwnAuthority] = useState(false);
  const [certificate, setCertificate] = useState("");
  const certificates = ownAuthority && certificate.trim() !== "" ? [certificate] : [];
  // The key that came with a link, kept while its details are retried by hand: an org with its
  // own certificate authority is found only once its certificate is given.
  const [linked, setLinked] = useState<EnrolmentLinkView | null>(link);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Message | null>(null);

  /** Finds the org a code is for, and goes on to it, or says why not. */
  const find = (at: string, with_: string, expected: string | null): void => {
    setBusy(true);
    setFailure(null);
    bridge
      .preview(at.trim(), certificates)
      .then((org) => {
        // The key the server holds must be the one the code came with. If not, this is not
        // the org the person was sent to, and it goes no further (spec 5.2).
        if (expected !== null && org.fingerprint !== expected) {
          setFailure(msg("join-key-mismatch"));
          return;
        }
        setMatches(false);
        setStep({ kind: "org", org, address: at.trim(), code: with_.trim(), expected });
      })
      .catch((error: unknown) => setFailure(describe(error)))
      .finally(() => setBusy(false));
  };

  const follow = (read: EnrolmentLinkView): void => {
    setLinked(read);
    setAddress(read.address);
    setCode(read.code);
    find(read.address, read.code, read.fingerprint);
  };

  // A link opened from outside: straight to its org.
  const linkKey = link === null ? null : `${link.address} ${link.code}`;
  useEffect(() => {
    if (link !== null) follow(link);
    // Followed once per link; `follow` is made anew each render.
  }, [linkKey]);

  const scan = (): void => {
    setFailure(null);
    bridge
      .shellScan(scanWords(t))
      .then((scanned) => {
        switch (scanned.kind) {
          case "code":
            return bridge.readEnrolmentLink(scanned.text).then(follow, () => setFailure(msg("join-not-a-code")));
          case "byHand":
            setStep({ kind: "details" });
            return;
          case "unavailable":
            setFailure(msg("join-camera-unavailable"));
            return;
          case "closed":
            return;
        }
      })
      .catch((error: unknown) => setFailure(describe(error)));
  };

  const back = (): void => {
    setFailure(null);
    setLinked(null);
    if (link !== null && onCancel !== undefined) {
      onCancel();
    } else {
      setStep({ kind: touch ? "start" : "details" });
    }
  };

  const shown = failure === null ? null : t(failure);

  switch (step.kind) {
    case "start":
      return <JoinStart onScan={scan} onByHand={() => setStep({ kind: "details" })} failure={shown} />;
    case "details":
      return (
        <EnterDetails
          address={address}
          code={code}
          onAddress={setAddress}
          onCode={setCode}
          // Retried from a link, the link's key is still the one to find.
          onContinue={() => find(address, code, linked !== null && linked.address === address.trim() && linked.code === code.trim() ? linked.fingerprint : null)}
          ownAuthority={ownAuthority}
          onOwnAuthority={setOwnAuthority}
          certificate={certificate}
          onCertificate={setCertificate}
          onScan={touch ? scan : undefined}
          busy={busy}
          failure={shown}
        />
      );
    case "org": {
      const { org, expected, address: at } = step;
      const join = (): void => {
        setBusy(true);
        setFailure(null);
        bridge
          .enrol({ address: at, fingerprint: org.fingerprint, code: step.code, deviceName: deviceName.trim(), certificates })
          .then(onEnrolled)
          // The server says no more than that the code was refused, so as not to tell a guesser
          // which codes exist; the person is told what that can mean.
          .catch((error: unknown) => setFailure(refusedCode(error) ? msg("join-code-refused") : describe(error)))
          .finally(() => setBusy(false));
      };
      return (
        <JoinOrg
          org={{ name: org.name, color: orgColor(org.fingerprint), address: org.host, fingerprint: grouped(org.fingerprint) }}
          verified={expected !== null}
          matches={matches}
          onMatches={setMatches}
          deviceName={deviceName}
          onDeviceName={setDeviceName}
          onJoin={join}
          onBack={back}
          busy={busy}
          failure={shown}
        />
      );
    }
  }
}
