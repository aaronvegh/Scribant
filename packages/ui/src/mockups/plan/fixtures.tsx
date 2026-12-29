/**
 * The Release 0.3 plan, as the editor's mockups show it (Mockups/Docs editor, Mockups/iOS Docs):
 * the plan now, with suggestions in it, and compared with a version; its comments, suggestions
 * and versions. Invented people and words, at Chat's fixed time.
 */

import type { JSONContent } from "@tiptap/core";

import { JONAS, LENA, MAYA, PRIYA, SAM } from "../../chat/fixtures.tsx";
import type { CommentThread, DocVersion, Suggestion } from "../../docs/types.ts";
import { at } from "../fixtures.tsx";

type Inline = JSONContent;

const t = (text: string, ...marks: JSONContent["marks"][]): Inline => ({ type: "text", text, ...(marks[0] === undefined ? {} : { marks: marks[0] }) });
const comment = (id: string) => [{ type: "comment", attrs: { id } }];
const added = (id: string, by: string) => [{ type: "insertion", attrs: { id, by } }];
const removed = (id: string, by: string) => [{ type: "deletion", attrs: { id, by } }];
const p = (...content: Inline[]): JSONContent => ({ type: "paragraph", content });
const h = (level: number, text: string): JSONContent => ({ type: "heading", attrs: { level }, content: [t(text)] });
const li = (...content: Inline[]): JSONContent => ({ type: "listItem", content: [p(...content)] });
const cell = (kind: "tableHeader" | "tableCell", text: string): JSONContent => ({ type: kind, content: [p(t(text))] });
const row = (kind: "tableHeader" | "tableCell", ...texts: string[]): JSONContent => ({ type: "tableRow", content: texts.map((x) => cell(kind, x)) });

/** The plan, with what changes between versions and suggestions given as parts. */
function plan({ ships, risks }: { readonly ships: Inline[]; readonly risks: Inline[] }): JSONContent {
  return {
    type: "doc",
    content: [
      h(1, "Release 0.3 plan"),
      p(
        t("Release 0.3 brings support tickets, mail from outside and the Issues app to everyone at Northwind Labs. This page is the plan: what ships, who owns it, and "),
        t("when we freeze", comment("c2")),
        t("."),
      ),
      h(2, "What ships"),
      {
        type: "bulletList",
        content: [li(t("Support tickets in Mail, with internal notes")), li(t("Mail from outside, through the gateway, with quarantine")), li(...ships)],
      },
      h(2, "Dates"),
      {
        type: "table",
        content: [row("tableHeader", "Milestone", "Date", "Owner"), row("tableCell", "Feature freeze", "Tue, Dec 1", "Jonas Weber"), row("tableCell", "Release candidate", "Thu, Dec 3", "Maya Chen"), row("tableCell", "Release", "Fri, Dec 4", "Sam Ortiz")],
      },
      h(2, "Risks"),
      p(...risks),
      p(t("Sync after sleep (BUG-142) must be fixed before the freeze. Jonas has a fix in review.")),
    ],
  };
}

const spamRisk = (...tail: Inline[]): Inline[] => [t("The gateway's spam scoring needs "), t("a week of real mail", comment("c1")), t(" before we trust it. "), ...tail];

export const now = plan({ ships: [t("Issues, with milestones, a board and triage")], risks: spamRisk(t("We will run it on our own inbox first.")) });

export const suggested = plan({
  ships: [t("Issues, with milestones, a board"), t(" and triage", added("s1", MAYA)), t(", linked to support tickets", added("s2", PRIYA))],
  risks: spamRisk(t("We will run it on our own inbox "), t("first", removed("s3", MAYA)), t("from Monday", added("s3", MAYA)), t(".")),
});

/** "Sent to the team" against now: what was added since, and what was taken out. */
export const compared = plan({
  ships: [t("Issues"), t(", with milestones, a board and triage", added("v1", MAYA))],
  risks: [
    t("The gateway's spam scoring needs "),
    t("two weeks", removed("v2", SAM)),
    t("a week", added("v2", SAM)),
    t(" of real mail before we trust it. "),
    t("We will run it on our own inbox first.", added("v3", JONAS)),
  ],
});

export const threads: readonly CommentThread[] = [
  {
    id: "c2",
    quote: "when we freeze",
    messages: [
      { id: "m1", by: JONAS, at: at(10, 12), body: "Can the freeze move to Wednesday? The Outlook fix needs one more day." },
      { id: "m2", by: MAYA, at: at(10, 30), body: "Fine by me if the RC still goes out Thursday." },
    ],
  },
  {
    id: "c1",
    quote: "a week of real mail",
    messages: [{ id: "m3", by: LENA, at: at(11, 5), body: "Our inbox gets about 400 mails a day. Is a week enough to tune the score?" }],
  },
];

export const suggestions: readonly Suggestion[] = [
  { id: "s1", by: MAYA, at: at(13, 40), inserted: " and triage", deleted: null },
  { id: "s2", by: PRIYA, at: at(13, 52), inserted: ", linked to support tickets", deleted: null },
  { id: "s3", by: MAYA, at: at(13, 44), inserted: "from Monday", deleted: "first" },
];

export const versions: readonly DocVersion[] = [
  { id: "now", name: null, at: at(14, 2), by: [SAM, MAYA, JONAS] },
  { id: "v4", name: null, at: at(16, 10, -1), by: [MAYA, JONAS] },
  { id: "v3", name: "Sent to the team", at: at(9, 30, -2), by: [SAM] },
  { id: "v2", name: null, at: at(17, 45, -3), by: [SAM, LENA] },
  { id: "v1", name: "First draft", at: at(11, 0, -6), by: [SAM] },
];
