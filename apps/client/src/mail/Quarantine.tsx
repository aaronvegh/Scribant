/**
 * Mail held in quarantine, as its mailbox's people read it (spec 6.8, decision 0100): as plain
 * text, with why it was held and what the checks found, to release to the Inbox or delete.
 */

import type { ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { MailItemView } from "@scribant/bridge";
import { MailPlaceholder, QuarantineReader, quarantineReason, useChat, useStrings, type CheckResult } from "@scribant/ui";

import { describe } from "../errors.ts";
import { useLive } from "../useLive.ts";

function result(value: string): CheckResult {
  return value === "pass" || value === "fail" ? value : "none";
}

/** Rich text's words alone: a line for each block, links as their words. */
export function plainText(node: unknown): string {
  if (typeof node !== "object" || node === null) return "";
  const n = node as { readonly type?: unknown; readonly text?: unknown; readonly content?: unknown };
  if (n.type === "text" && typeof n.text === "string") return n.text;
  if (n.type === "hardBreak") return "\n";
  const children = Array.isArray(n.content) ? n.content.map(plainText) : [];
  const block = n.type === "paragraph" || n.type === "heading" || n.type === "listItem" || n.type === "blockquote" || n.type === "codeBlock";
  return children.join("") + (block ? "\n" : "");
}

export interface QuarantineProps {
  readonly account: string;
  /** The held item. */
  readonly item: string;
  /** Once it is released or deleted. */
  readonly onDone: () => void;
  readonly onFail: (error: unknown) => void;
}

/** One held item, read in the reading pane. */
export function Quarantine({ account, item, onDone, onFail }: QuarantineProps): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const live = useLive(account, { kind: "mailConversation", conversation: item });
  if (live.state === "failed") return <MailPlaceholder>{t("mail-app-failed", { detail: t(describe(live.error)) })}</MailPlaceholder>;
  if (live.state !== "ready") return <MailPlaceholder>{t("mail-app-loading")}</MailPlaceholder>;
  const held = (live.value.items as readonly MailItemView[]).find((i) => i.id === item) ?? null;
  const outside = held?.outside ?? null;
  if (held === null || outside === null || outside.quarantine === null) return <MailPlaceholder>{t("mail-app-gone")}</MailPlaceholder>;
  const from = person(held.from);
  const address = from.address ?? from.name;
  return (
    <QuarantineReader
      mail={{
        id: held.id,
        name: from.name,
        address,
        subject: held.subject === "" ? t("mail-app-no-subject") : held.subject,
        at: held.at,
        text: plainText(held.body).trim(),
        reason: quarantineReason(outside.quarantine, address),
        checks: { spf: result(outside.checks.spf), dkim: result(outside.checks.dkim), dmarc: result(outside.checks.dmarc) },
        score: outside.checks.score,
        attachments: held.attachments.map((a) => a.name ?? t("mail-app-file")),
      }}
      onRelease={() => {
        bridge.releaseHeldMail(account, held.id).then(onDone, onFail);
      }}
      onDelete={() => {
        bridge.deleteHeldMail(account, held.id).then(onDone, onFail);
      }}
    />
  );
}
