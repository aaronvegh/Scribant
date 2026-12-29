/**
 * Dialogs and sheets (spec 9.2): views that take the whole of someone's attention until they are
 * done with them. Both are modal: the app behind is dimmed and inert, focus stays inside, and
 * focus returns to the control that opened them when they close.
 *
 * - A `Dialog` asks one question: "Delete #platform-dev?". Its title is the question, its text
 *   what follows from the answer, and its buttons the answers. It is an alert dialog, read in
 *   full when it opens; Escape answers "cancel".
 * - A `Sheet` holds a task or settings, like Appearance. It has a title, a close button and room
 *   to scroll. On a narrow screen it rises from the bottom, as sheets do on iPhone.
 *
 *     <DialogTrigger>
 *       <Button variant="danger">Delete channel</Button>
 *       <Dialog
 *         title="Delete #platform-dev?"
 *         actions={(close) => (
 *           <>
 *             <Button onPress={close} autoFocus>Cancel</Button>
 *             <Button variant="danger" onPress={() => { remove(); close(); }}>Delete</Button>
 *           </>
 *         )}
 *       >
 *         Its messages are deleted for everyone. This cannot be undone.
 *       </Dialog>
 *     </DialogTrigger>
 *
 * Either can be opened without a trigger, with `isOpen` and `onOpenChange`.
 */

import { X } from "lucide-react";
import { useId, type ReactNode } from "react";
import { Dialog as AriaDialog, Heading, Modal, ModalOverlay } from "react-aria-components";

import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";

import "./dialog.css";

export { DialogTrigger } from "react-aria-components";

/** Opening and closing without a trigger. */
interface Control {
  readonly isOpen?: boolean;
  readonly defaultOpen?: boolean;
  readonly onOpenChange?: (isOpen: boolean) => void;
}

function controlProps({ isOpen, defaultOpen, onOpenChange }: Control) {
  return {
    ...(isOpen === undefined ? {} : { isOpen }),
    ...(defaultOpen === undefined ? {} : { defaultOpen }),
    ...(onOpenChange === undefined ? {} : { onOpenChange }),
  };
}

/** Content that may need to close its dialog: given `close`, it returns what to show. */
export type Closable = ReactNode | ((close: () => void) => ReactNode);

function render(content: Closable, close: () => void): ReactNode {
  return typeof content === "function" ? content(close) : content;
}

export interface DialogProps extends Control {
  /** The question, as a sentence: "Delete #platform-dev?" */
  readonly title: string;
  /** What follows from the answer. */
  readonly children?: ReactNode;
  /** The answers, as buttons: the safe one first, the one that acts last. */
  readonly actions: (close: () => void) => ReactNode;
  /** Close on a press outside, as well as on Escape. Off by default: an answer is expected. */
  readonly isDismissable?: boolean;
}

export function Dialog({ title, children, actions, isDismissable = false, ...control }: DialogProps): ReactNode {
  const messageId = useId();
  return (
    <ModalOverlay className="cl-modal-overlay" isDismissable={isDismissable} {...controlProps(control)}>
      <Modal className="cl-modal cl-dialog-modal">
        <AriaDialog
          className="cl-dialog"
          role="alertdialog"
          {...(children === undefined ? {} : { "aria-describedby": messageId })}
        >
          {({ close }) => (
            <>
              <Heading slot="title" className="cl-dialog-title">
                {title}
              </Heading>
              {children !== undefined && (
                <div id={messageId} className="cl-dialog-message">
                  {children}
                </div>
              )}
              <div className="cl-dialog-actions">{actions(close)}</div>
            </>
          )}
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

export interface SheetProps extends Control {
  readonly title: string;
  readonly children: Closable;
  /** Buttons along the bottom, such as Cancel and Save. A sheet of settings that apply at once needs none. */
  readonly footer?: Closable;
  /** The close button's name for assistive technology; "Close" if not given. */
  readonly closeLabel?: string;
  /**
   * Close on a press outside, as well as on Escape and the close button. On by default; turn it
   * off for a sheet with unsaved input.
   */
  readonly isDismissable?: boolean;
}

export function Sheet({ title, children, footer, closeLabel, isDismissable = true, ...control }: SheetProps): ReactNode {
  const t = useStrings();
  return (
    <ModalOverlay className="cl-modal-overlay cl-sheet-overlay" isDismissable={isDismissable} {...controlProps(control)}>
      <Modal className="cl-modal cl-sheet-modal">
        <AriaDialog className="cl-sheet">
          {({ close }) => (
            <>
              <div className="cl-sheet-header">
                <Heading slot="title" className="cl-sheet-title">
                  {title}
                </Heading>
                <Button slot="close" variant="quiet" icon={X} aria-label={closeLabel ?? t("sheet-close")} />
              </div>
              <div className="cl-sheet-body">{render(children, close)}</div>
              {footer !== undefined && <div className="cl-sheet-footer">{render(footer, close)}</div>}
            </>
          )}
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}
