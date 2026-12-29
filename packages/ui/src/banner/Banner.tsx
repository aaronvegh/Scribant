/**
 * A banner: a notice at the top of what it is about (spec 9.2). The outside-sender notice above a
 * message from outside the team, a failed sync above a document.
 *
 *     <Banner tone="outside" title="From outside your team.">
 *       dana@northwind.example came in through the mail gateway.
 *     </Banner>
 *
 * A banner that is there when its view opens is read in place. One that appears while someone
 * works is announced if it is `live`: politely, or at once for `danger`. A live banner must be
 * rendered, even empty, before its text arrives, or assistive technology may not hear it.
 */

import { CircleAlert, CircleCheck, Info, ShieldAlert, X, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";

import "../controls.css";
import { useStrings } from "../l10n/Strings.tsx";

import "./banner.css";

/**
 * What a banner is about, by its colour and icon.
 *
 * - `info`: something to know: "This document is shared with Northwind."
 * - `outside`: from outside the team, always amber (spec 9.7).
 * - `success`: something finished: "Export ready."
 * - `danger`: something failed or needs action now: "Changes could not be saved."
 */
export type BannerTone = "info" | "outside" | "success" | "danger";

const ICONS: Readonly<Record<BannerTone, LucideIcon>> = {
  info: Info,
  outside: ShieldAlert,
  success: CircleCheck,
  danger: CircleAlert,
};

export interface BannerProps {
  readonly tone?: BannerTone;
  /** The first words, in bold: what happened, as a sentence. */
  readonly title: string;
  /** More about it, after the title. */
  readonly children?: ReactNode;
  /** Replaces the tone's icon. The icon is decorative: the text says what the banner means. */
  readonly icon?: LucideIcon;
  /** Buttons for what can be done about it. */
  readonly actions?: ReactNode;
  /** Shows a close button; called when it is pressed. */
  readonly onDismiss?: () => void;
  /** The close button's name for assistive technology. */
  readonly dismissLabel?: string;
  /** Announce the banner when it appears or changes (see above). */
  readonly live?: boolean;
}

export function Banner({
  tone = "info",
  title,
  children,
  icon,
  actions,
  onDismiss,
  dismissLabel,
  live = false,
}: BannerProps): ReactNode {
  const t = useStrings();
  const Icon = icon ?? ICONS[tone];
  const role = live ? (tone === "danger" ? "alert" : "status") : undefined;
  return (
    <div className="cl-banner" data-tone={tone} {...(role === undefined ? {} : { role })}>
      <div className="cl-banner-body">
        <span className="cl-banner-icon-box">
          <Icon className="cl-banner-icon" aria-hidden="true" focusable="false" />
        </span>
        <p className="cl-banner-text">
          <strong className="cl-banner-title">{title}</strong>
          {children !== undefined && <> {children}</>}
        </p>
      </div>
      {actions !== undefined && <div className="cl-banner-actions">{actions}</div>}
      {onDismiss !== undefined && (
        <AriaButton className="cl-banner-dismiss" aria-label={dismissLabel ?? t("banner-dismiss")} onPress={onDismiss}>
          <X className="cl-banner-dismiss-icon" aria-hidden="true" focusable="false" />
        </AriaButton>
      )}
    </div>
  );
}
