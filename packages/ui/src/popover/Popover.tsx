/**
 * A popover (spec 9.2): a small panel by the control that opened it, for things that belong to that
 * control, such as a list's filters or a person's card. It is a dialog: focus moves into it, stays
 * there with Tab, and returns to the control when it closes with Escape or a press outside.
 *
 *     <DialogTrigger>
 *       <Button icon={Filter}>Filters</Button>
 *       <Popover title="Filters">…</Popover>
 *     </DialogTrigger>
 *
 * For a list of commands, use a Menu; for something that needs the whole of someone's attention,
 * a Dialog or Sheet.
 */

import type { ReactNode } from "react";
import { Dialog, Heading, Popover as AriaPopover, type Placement } from "react-aria-components";

import "../overlay/floating.css";
import "./popover.css";

interface Common {
  readonly children: ReactNode | ((close: () => void) => ReactNode);
  readonly placement?: Placement;
}

/** A popover with a visible title, which names it. */
type Titled = Common & { readonly title: string; readonly "aria-label"?: never };

/** A popover whose content makes its purpose plain without a title: it still needs a name. */
type Untitled = Common & { readonly title?: never; readonly "aria-label": string };

export type PopoverProps = Titled | Untitled;

export function Popover({ title, children, placement = "bottom start", "aria-label": label }: PopoverProps): ReactNode {
  return (
    <AriaPopover className="cl-floating cl-popover" placement={placement} offset={6}>
      <Dialog className="cl-popover-dialog" {...(label === undefined ? {} : { "aria-label": label })}>
        {({ close }) => (
          <>
            {title !== undefined && (
              <Heading slot="title" className="cl-popover-title">
                {title}
              </Heading>
            )}
            {typeof children === "function" ? children(close) : children}
          </>
        )}
      </Dialog>
    </AriaPopover>
  );
}
