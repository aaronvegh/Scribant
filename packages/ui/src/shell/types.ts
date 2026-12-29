import type { GlyphColor } from "@scribant/tokens";
import type { LucideIcon } from "lucide-react";

/** An app as the shell shows it: built in, or the team's own (spec 9.6). */
export interface ShellApp {
  readonly id: string;
  readonly name: string;
  readonly icon: LucideIcon;
  readonly color: GlyphColor;
}

/** Where the shell runs: the Mac draws window controls in the bar; the iPhone puts the bar at the bottom. */
export type Device = "mac" | "ipad" | "iphone";
