/**
 * Tabs inside a view: a record's Details and Activity, a settings sheet's sections (spec 9.2).
 * The shell's app tabs are a different component (decision 0020). Arrow keys move between tabs
 * and choose them; Tab moves into the panel.
 *
 *     <Tabs>
 *       <TabList aria-label="Bug">
 *         <Tab id="details">Details</Tab>
 *         <Tab id="activity">Activity</Tab>
 *       </TabList>
 *       <TabPanel id="details">…</TabPanel>
 *       <TabPanel id="activity">…</TabPanel>
 *     </Tabs>
 */

import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import {
  Tab as AriaTab,
  TabList as AriaTabList,
  TabPanel as AriaTabPanel,
  Tabs as AriaTabs,
  type Key,
  type TabListProps as AriaTabListProps,
  type TabPanelProps as AriaTabPanelProps,
  type TabsProps as AriaTabsProps,
} from "react-aria-components";

import "../controls.css";
import "./tabs.css";

export interface TabsProps extends Omit<AriaTabsProps, "className" | "style"> {}

export function Tabs(props: TabsProps): ReactNode {
  return <AriaTabs {...props} className="cl-tabs" />;
}

export interface TabListProps<T extends object> extends Omit<AriaTabListProps<T>, "className" | "style"> {}

export function TabList<T extends object>(props: TabListProps<T>): ReactNode {
  return <AriaTabList<T> {...props} className="cl-tab-list" />;
}

export interface TabProps {
  readonly id: Key;
  readonly children: string;
  readonly icon?: LucideIcon;
  readonly isDisabled?: boolean;
}

export function Tab({ id, children, icon: Icon, isDisabled = false }: TabProps): ReactNode {
  return (
    <AriaTab id={id} isDisabled={isDisabled} className="cl-tab">
      {Icon !== undefined && <Icon className="cl-tab-icon" aria-hidden="true" focusable="false" />}
      {children}
    </AriaTab>
  );
}

export interface TabPanelProps extends Omit<AriaTabPanelProps, "className" | "style"> {}

export function TabPanel(props: TabPanelProps): ReactNode {
  return <AriaTabPanel {...props} className="cl-tab-panel" />;
}
