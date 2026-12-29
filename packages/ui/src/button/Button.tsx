/**
 * A button (spec 9.2), on React Aria's, so that it presses the same way with a pointer, touch,
 * the keyboard and assistive technology, and shows its focus ring only for keyboard focus.
 */

import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Button as AriaButton, type ButtonProps as AriaButtonProps } from "react-aria-components";

import "../controls.css";
import "./button.css";

/**
 * How much a button stands out.
 *
 * - `primary`: the one action a view most expects, filled with the accent.
 * - `secondary`: other actions, on the chip fill with a border.
 * - `quiet`: actions in toolbars and lists, with no fill until pointed at.
 * - `danger`: an action that deletes or cannot be undone, on the danger fill.
 */
export type ButtonVariant = "primary" | "secondary" | "quiet" | "danger";

type Common = Omit<AriaButtonProps, "children" | "className" | "style" | "isPending"> & {
  readonly variant?: ButtonVariant;
};

/** A button with a visible label, and an icon before it if wanted. */
type Labelled = Common & {
  readonly children: ReactNode;
  readonly icon?: LucideIcon;
};

/** A button showing only an icon: it must name its action for assistive technology. */
type IconOnly = Common & {
  readonly children?: never;
  readonly icon: LucideIcon;
  readonly "aria-label": string;
};

export type ButtonProps = Labelled | IconOnly;

export function Button({ variant = "secondary", icon: Icon, children, ...props }: ButtonProps): ReactNode {
  const iconOnly = children === undefined;
  return (
    <AriaButton {...props} className="cl-button" data-variant={variant} data-icon-only={iconOnly || undefined}>
      {Icon !== undefined && <Icon className="cl-button-icon" aria-hidden="true" focusable="false" />}
      {children}
    </AriaButton>
  );
}
