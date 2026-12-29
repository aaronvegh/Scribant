/**
 * A tree: folders in Docs, mailboxes in Mail, channel groups in Chat (spec 9.2). React Aria gives
 * arrow keys (right opens a branch, left closes it or moves to its parent), typeahead and
 * selection.
 *
 *     <Tree aria-label="Folders" defaultExpandedKeys={["design"]}>
 *       <TreeItem id="design" title="Design" icon={Folder}>
 *         <TreeItem id="mockups" title="Mockups" icon={Folder} />
 *       </TreeItem>
 *     </Tree>
 */

import { ChevronRight, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import {
  Button,
  Tree as AriaTree,
  TreeItem as AriaTreeItem,
  TreeItemContent,
  type Key,
  type TreeProps as AriaTreeProps,
} from "react-aria-components";

import { ItemText } from "../collection/ItemText.tsx";

import "../controls.css";
import "./tree.css";

export interface TreeProps<T extends object> extends Omit<AriaTreeProps<T>, "className" | "style" | "renderEmptyState"> {
  /** What the tree says when it is empty. */
  readonly emptyMessage?: string;
}

export function Tree<T extends object>({ emptyMessage, ...props }: TreeProps<T>): ReactNode {
  return (
    <AriaTree<T>
      {...props}
      className="cl-tree"
      {...(emptyMessage === undefined ? {} : { renderEmptyState: () => <div className="cl-collection-empty">{emptyMessage}</div> })}
    />
  );
}

export interface TreeItemProps {
  readonly id?: Key;
  /** The item's name: shown, read, and matched when typing. */
  readonly title: string;
  readonly icon?: LucideIcon;
  /** Bold, for an item that needs attention: a mailbox with unread mail. */
  readonly emphasized?: boolean;
  /** After the name: a count. Shown, and read as part of the item. */
  readonly trailing?: string;
  readonly isDisabled?: boolean;
  readonly onAction?: () => void;
  /** The items inside this one. */
  readonly children?: ReactNode;
}

export function TreeItem({ id, title, icon: Icon, emphasized = false, trailing, isDisabled = false, onAction, children }: TreeItemProps): ReactNode {
  return (
    <AriaTreeItem
      {...(id === undefined ? {} : { id })}
      {...(onAction === undefined ? {} : { onAction })}
      // The item's name is all of its text: "Inbox, 12". Typing to jump matches from the start.
      textValue={trailing === undefined ? title : `${title}, ${trailing}`}
      isDisabled={isDisabled}
      className="cl-tree-item"
    >
      <TreeItemContent>
        {({ hasChildItems }) => (
          <>
            {hasChildItems ? (
              <Button slot="chevron" className="cl-tree-chevron">
                <ChevronRight className="cl-tree-chevron-icon" aria-hidden="true" focusable="false" />
              </Button>
            ) : (
              <span className="cl-tree-chevron" aria-hidden="true" />
            )}
            {Icon !== undefined && <Icon className="cl-tree-icon" aria-hidden="true" focusable="false" />}
            <ItemText label={title} emphasized={emphasized} />
            {trailing !== undefined && <span className="cl-tree-trailing">{trailing}</span>}
          </>
        )}
      </TreeItemContent>
      {children}
    </AriaTreeItem>
  );
}
