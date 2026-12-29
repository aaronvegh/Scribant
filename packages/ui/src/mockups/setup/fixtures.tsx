/**
 * A terminal, for the mockup of setting up a server (Phase 4 plan steps 2 and 6): the installer
 * is a command, so its mockup is what it prints. Stories only: the installer's words are the
 * server's, in Rust, when it is built.
 */

import type { ReactNode } from "react";

import "./terminal.css";

export function Terminal({ title, children }: { readonly title: string; readonly children: ReactNode }): ReactNode {
  return (
    <div className="story-terminal" role="region" aria-label={title}>
      <div className="story-terminal-bar">
        <span className="story-terminal-dots" aria-hidden="true">
          <span />
          <span />
          <span />
        </span>
        <span className="story-terminal-title">{title}</span>
      </div>
      <pre className="story-terminal-text">{children}</pre>
    </div>
  );
}

/** What the person typed. */
export function Typed({ children }: { readonly children: ReactNode }): ReactNode {
  return <span className="story-terminal-typed">{children}</span>;
}

/** A heading: a question's number and name. */
export function Heading({ children }: { readonly children: ReactNode }): ReactNode {
  return <span className="story-terminal-heading">{children}</span>;
}

/** A check that passed. */
export function Good({ children }: { readonly children: ReactNode }): ReactNode {
  return <span className="story-terminal-good">{children}</span>;
}

/** Words to read twice. */
export function Strong({ children }: { readonly children: ReactNode }): ReactNode {
  return <span className="story-terminal-strong">{children}</span>;
}

/** Less important words. */
export function Quiet({ children }: { readonly children: ReactNode }): ReactNode {
  return <span className="story-terminal-quiet">{children}</span>;
}

/** The QR code the installer prints. A terminal draws it with half blocks; the mockup draws the app's. */
export function TerminalQr({ children }: { readonly children: ReactNode }): ReactNode {
  return <span className="story-terminal-qr">{children}</span>;
}
