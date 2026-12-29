# 0177: Issues in the native Mac app

- **Date:** 2026-12-13
- **Status:** Decided by Aaron, on the mocks in `spikes/6-native-mac`.
- **Spec sections:** 8.11
- **Changes:** [0104](0104-the-issues-app.md) (how the app lays Issues out)

## Question

Decision 0104 says what Issues holds and how the app before the native one showed it. The first native mock of Issues, drawn to judge the look, did not follow it: it listed every list in the sidebar. A second set of mocks followed 0104, and differed from the earlier app in three places.

## Decision

- **One list at a time**, as 0104 has it. The list is chosen in a menu at the top of the sidebar, which also edits the list and makes a new one. Under it are the list's views, its open milestones and its components.
- **The list layout groups issues by status**, what is being worked on first, where the earlier app had a table with a Status column. The board is as it was.
- **Mark Fixed, or Reopen, and a More menu** (Assign to Me, Edit Issue) are in the window's toolbar, as Mail's actions are.
- **An issue is written in a window of its own**, like new mail (0176), where the earlier app used a sheet: the list, or the mail it is about, can be read beside it. Changing an issue's title and description uses the same window. Closing one with something written asks before discarding it.

## Why

A window can be moved aside, which a sheet cannot. Grouping by status says what a list's rows have in common without a column for it.

## Consequences

- An issue being written is not kept as a draft: quitting loses it, and its window does not come back.
- Discuss in Chat waits for the native Chat to start a direct conversation.
