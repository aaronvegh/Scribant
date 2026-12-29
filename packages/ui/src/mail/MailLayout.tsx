/**
 * Mail's screen (spec 9.6, `focus-mail.png`): in a wide column, the mailboxes as a pane on the
 * left, the list in the middle and the reading pane on the right. In a column narrower than 900
 * px the mailboxes are the column title's panel, which the app gives the shell, and an open
 * conversation takes the list's place.
 */

import { createContext, useContext, type ReactNode } from "react";

import { useColumn, useStacked } from "../shell/Column.tsx";
import { PaneStack, type PhonePanes } from "../shell/Stack.tsx";

import "./mail-layout.css";

export interface MailLayoutProps {
  /** The mailboxes, shown as a pane when the column is wide. */
  readonly nav: ReactNode;
  /** The list. */
  readonly list: ReactNode;
  /** The open conversation, or what stands in its place. */
  readonly reader: ReactNode;
  /** Whether a conversation is open: in a narrow column it then takes the list's place. */
  readonly reading: boolean;
  /** On the iPhone: the three as screens, each over the one before (decision 0120). */
  readonly phone?: PhonePanes;
}

/** Whether Mail is laid out for a narrow column. */
const NarrowContext = createContext(false);

/** Whether the Mail layout around this is narrow; false outside one. */
export function useMailNarrow(): boolean {
  const stacked = useStacked();
  return useContext(NarrowContext) || stacked;
}

export function MailLayout({ nav, list, reader, reading, phone }: MailLayoutProps): ReactNode {
  const { narrow, pair, phone: onPhone } = useColumn();
  if (onPhone && phone !== undefined) {
    return (
      <NarrowContext.Provider value>
        <PaneStack nav={nav} list={list} detail={reader} reading={reading} phone={phone} />
      </NarrowContext.Provider>
    );
  }
  if (pair) {
    // Two panes: the list beside the conversation, with the mailboxes in the column's title.
    return (
      <div className="cl-mail cl-mail-pair">
        <div className="cl-mail-list">{list}</div>
        <div className="cl-mail-reader">{reader}</div>
      </div>
    );
  }
  if (narrow) {
    return (
      <NarrowContext.Provider value>
        <div className="cl-mail cl-mail-narrow">{reading ? reader : list}</div>
      </NarrowContext.Provider>
    );
  }
  return (
    <div className="cl-mail">
      <div className="cl-mail-nav">{nav}</div>
      <div className="cl-mail-list">{list}</div>
      <div className="cl-mail-reader">{reader}</div>
    </div>
  );
}

/** What the reading pane shows before a conversation is chosen, or while it loads. */
export function MailPlaceholder({ children }: { readonly children: ReactNode }): ReactNode {
  return <div className="cl-mail-placeholder">{children}</div>;
}
