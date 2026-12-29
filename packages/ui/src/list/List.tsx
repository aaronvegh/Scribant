/**
 * A list of rows: messages in a mailbox, channels, people, files (spec 9.2). React Aria's grid
 * list gives arrow keys, typeahead, single or multiple selection with a checkbox per row, and an
 * action when a row is opened.
 *
 * A long list sets `virtualized`, so that only the rows on screen are drawn: spec 9.4 asks for 60
 * frames a second when scrolling long lists. A virtualized list fills its container's height, so
 * the container gives it one.
 */

import type { ReactNode } from "react";
import {
  GridList,
  GridListItem,
  ListLayout,
  Virtualizer,
  type GridListProps,
  type Key,
} from "react-aria-components";

import { ItemText } from "../collection/ItemText.tsx";
import { SelectionCheckbox } from "../collection/SelectionCheckbox.tsx";

import "../controls.css";
import "./list.css";

export interface ListProps<T extends object> extends Omit<GridListProps<T>, "className" | "style" | "layout" | "renderEmptyState"> {
  /** Draw only the rows on screen. The list then fills its container's height. */
  readonly virtualized?: boolean;
  /** What the list says when it has no rows: "No messages", say. */
  readonly emptyMessage?: string;
}

/** A row's height before it is measured, for the virtualizer: two lines of text and padding. */
const ESTIMATED_ROW = 52;

export function List<T extends object>({ virtualized = false, emptyMessage, selectionBehavior, ...props }: ListProps<T>): ReactNode {
  // With one row chosen at a time, the choice follows the arrow keys, as in Mail and Finder. With
  // several, each row has a checkbox to toggle it.
  const behavior = selectionBehavior ?? (props.selectionMode === "single" ? "replace" : "toggle");
  const list = (
    <GridList<T>
      {...props}
      selectionBehavior={behavior}
      className="cl-list"
      data-virtualized={virtualized || undefined}
      {...(emptyMessage === undefined ? {} : { renderEmptyState: () => <div className="cl-collection-empty">{emptyMessage}</div> })}
    />
  );
  // A virtualized list's scroller has no padding: the virtualizer lays rows out from the
  // scroller's edges and does not see CSS padding, so a row could come out wider than the list
  // or scrolled by the padding. The padding is on a frame around it instead.
  return virtualized ? (
    <div className="cl-list-frame">
      <Virtualizer layout={ListLayout} layoutOptions={{ estimatedRowHeight: ESTIMATED_ROW }}>
        {list}
      </Virtualizer>
    </div>
  ) : (
    list
  );
}

export interface ListItemProps {
  readonly id?: Key;
  /** The row's name: shown, read, and matched when typing. */
  readonly title: string;
  /** A second line: a preview, a role, a path. */
  readonly description?: string;
  /** Bold, for a row that needs attention, such as an unread message. */
  readonly emphasized?: boolean;
  /** Before the text: an avatar, an app glyph or an icon. Hidden from assistive technology. */
  readonly leading?: ReactNode;
  /** After the text: a time, a count. Shown, and read as part of the row. */
  readonly trailing?: string;
  readonly isDisabled?: boolean;
  readonly onAction?: () => void;
}

export function ListItem({ id, title, description, emphasized = false, leading, trailing, isDisabled = false, onAction }: ListItemProps): ReactNode {
  return (
    <GridListItem
      {...(id === undefined ? {} : { id })}
      {...(onAction === undefined ? {} : { onAction })}
      // The row's name is all of its text, read in the order it is shown. Typing to jump matches
      // from the start, so it still finds a row by its title.
      textValue={[title, description, trailing].filter((part) => part !== undefined).join(", ")}
      isDisabled={isDisabled}
      className="cl-list-item"
    >
      {({ selectionMode, selectionBehavior }) => (
        <>
          {selectionMode === "multiple" && selectionBehavior === "toggle" && <SelectionCheckbox />}
          {leading !== undefined && (
            <span className="cl-list-leading" aria-hidden="true">
              {leading}
            </span>
          )}
          <ItemText label={title} description={description} emphasized={emphasized} />
          {trailing !== undefined && <span className="cl-list-trailing">{trailing}</span>}
        </>
      )}
    </GridListItem>
  );
}
