/**
 * Mail from outside, as Mail's components take it (Phase 2 step 6, spec 6.8; decisions 0098 to
 * 0100).
 */

/** One of the gateway's checks on a sender. */
export type CheckResult = "pass" | "fail" | "none";

export interface SenderChecks {
  readonly spf: CheckResult;
  readonly dkim: CheckResult;
  readonly dmarc: CheckResult;
}

/** How a piece of mail came in through the gateway. */
export interface Arrival {
  /** The address it came from. */
  readonly address: string;
  readonly checks: SenderChecks;
  /** Remote images held back in it. */
  readonly images: number;
}

/**
 * Why the gateway held mail back (decision 0098): it failed the checks of the domain it claims
 * to be from, it scored as spam, or its checks could not run. Malware is refused, never held.
 */
export type QuarantineReason = { readonly kind: "forged"; readonly domain: string } | { readonly kind: "spam" } | { readonly kind: "failed" };

/** Mail held in quarantine, shown as text alone until it is released. */
export interface Quarantined {
  readonly id: string;
  readonly name: string;
  readonly address: string;
  readonly subject: string;
  readonly at: string;
  /** Its words as plain text, links not followed. */
  readonly text: string;
  readonly reason: QuarantineReason;
  readonly checks: SenderChecks;
  /** The spam score, if it was scored. */
  readonly score: number | null;
  /** The names of its files, held back. */
  readonly attachments: readonly string[];
}
