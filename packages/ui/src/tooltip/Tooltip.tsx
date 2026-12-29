/**
 * A tooltip (spec 9.2): a few words about a control, shown when a pointer rests on it or keyboard
 * focus reaches it, as on macOS. Touch has no hover, so a tooltip never holds anything a person
 * needs: an icon-only button names itself with `aria-label`, and its tooltip shows that name.
 *
 *     <Tooltip content="Archive">
 *       <Button icon={Archive} aria-label="Archive" variant="quiet" />
 *     </Tooltip>
 *
 * The trigger must be a React Aria control, such as our Button. Escape hides the tooltip.
 */

import type { ReactElement, ReactNode } from "react";
import { Tooltip as AriaTooltip, TooltipTrigger, type Placement } from "react-aria-components";

import "../overlay/floating.css";
import "./tooltip.css";

export interface TooltipProps {
  /** What the tooltip says: short, and only what the control's name and look do not. */
  readonly content: string;
  /** The control it describes. */
  readonly children: ReactElement;
  readonly placement?: Placement;
  /** Milliseconds a pointer rests before the tooltip shows. Keyboard focus shows it at once. */
  readonly delay?: number;
  readonly isDisabled?: boolean;
}

export function Tooltip({ content, children, placement = "top", delay = 700, isDisabled = false }: TooltipProps): ReactNode {
  return (
    <TooltipTrigger delay={delay} isDisabled={isDisabled}>
      {children}
      <AriaTooltip className="cl-floating cl-tooltip" placement={placement} offset={6}>
        {content}
      </AriaTooltip>
    </TooltipTrigger>
  );
}
