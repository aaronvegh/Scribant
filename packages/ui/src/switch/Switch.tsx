/**
 * A switch: a setting that takes effect at once, on or off. For a choice that is applied later,
 * with a form, use a checkbox.
 */

import type { ReactNode } from "react";
import { Switch as AriaSwitch, type SwitchProps as AriaSwitchProps } from "react-aria-components";

import "../controls.css";
import "./switch.css";

export interface SwitchProps extends Omit<AriaSwitchProps, "children" | "className" | "style"> {
  /** The setting's name, beside the switch. */
  readonly children: ReactNode;
}

export function Switch({ children, ...props }: SwitchProps): ReactNode {
  return (
    <AriaSwitch {...props} className="cl-switch">
      <span className="cl-switch-label">{children}</span>
      <span className="cl-switch-track" aria-hidden="true">
        <span className="cl-switch-thumb" />
      </span>
    </AriaSwitch>
  );
}
