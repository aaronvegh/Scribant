/**
 * The Search column (decision 0078): in a wide column, the sidebar as a pane on the left and the
 * results beside it. In a column narrower than 900 px the sidebar is the column title's panel,
 * which the app gives the shell, as Mail's mailboxes are.
 */

import type { ReactNode } from "react";

import { useColumn } from "../shell/Column.tsx";

import "./search.css";

export interface SearchLayoutProps {
  /** The words, filters, saved and recent searches, shown as a pane when the column is wide. */
  readonly sidebar: ReactNode;
  readonly results: ReactNode;
}

export function SearchLayout({ sidebar, results }: SearchLayoutProps): ReactNode {
  const { narrow } = useColumn();
  if (narrow) {
    return <div className="cl-search-column cl-search-column-narrow">{results}</div>;
  }
  return (
    <div className="cl-search-column">
      <div className="cl-search-side-pane">{sidebar}</div>
      <div className="cl-search-results-pane">{results}</div>
    </div>
  );
}
