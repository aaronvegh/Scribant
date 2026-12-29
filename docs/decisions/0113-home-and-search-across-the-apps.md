# 0113: Home and Search across the apps

- **Date:** 2026-11-23
- **Status:** Decided. Aaron chose Home's two new lists and approved their mockup (`docs/design/mockups/phase-2-home.png`); the rest are Claude's choices, as Aaron delegated the technical ones.
- **Spec sections:** 8.3, 8.4, 8.6, 8.11
- **Plan:** Phase 2 step 15, the client's part. The server's part (what search finds in documents, files, tickets and issues, and what documents notify) is decision 0114.

## Question

Phase 2 added tickets, issues, documents and files. Spec 8.6 has Home show "recently opened documents" and the person's assigned work, and has search cover documents and files. What do Home and Search show of the new apps, and how?

## Decision

### Home

- **Your issues** comes after Your tickets. It lists the issues assigned to the person that are not done (in triage, open or in progress), the most severe first, those without a severity last, then the most lately changed. Each row shows the issue's title, then its key, status, severity (when it has one) and list. A row opens the issue in Issues.
- **Recent documents** comes after Waiting on others. It lists the first five of Docs' Recent: the documents and files the person opened on this device, made or last changed, newest first (decision 0112). Each row shows the item's name and the folders it is in ("Platform › Releases", or "My files"). A row opens it in Docs.
- **Your tickets** is unchanged (decision 0103). An end-to-end test now follows it: a ticket appears once the person claims it, shows waiting, leaves when solved, and comes back when the customer writes again.
- Every org together: issues are put in the same order across orgs, and documents are the newest five across them.
- Both lists come from what the device holds (`LocalStore::home_issues` and `home_documents`), so Home stays offline-first and follows each change as a live query.
- Neither enters "Needs you", whose rules stay as decision 0078 set them.

### Search

- **Kinds:** the Kind filter adds Documents (`coldline.docs.document`) and Issues (`coldline.issues.issue` and `coldline.issues.comment`). Files stays as it was.
- **Results:** documents, folders, issue lists, issues and their comments each have an icon, and open in their app as decision 0112 routes them.

## Why

- **Your issues mirrors Your tickets:** both are work assigned to the person. Done issues are left out, as solved tickets are.
- **Severity orders issues,** as priority orders tickets. Issues have no priority (decision 0104).
- **Recent documents reuses Docs' Recent** rather than tracking openings a second way, so the two lists always agree.

## Consequences

- `coldline-client-core`: `HomeOverview` gains `issues` (`HomeIssue`) and `documents` (`HomeDocument`). These come from `LocalStore::home_issues` and `LocalStore::home_documents`.
- `@coldline/ui`: `HomeIssue`, `HomeDocument`, the two lists, and the search kinds and icons.
- The app: Home maps and orders the new lists, and names My files and Templates in a path.
- Tests:
  - `coldline-client-core/tests/home.rs`, `home_follows_the_users_issues_and_the_documents_they_open`;
  - Home's tickets in `tests/mail_outside.rs`;
  - unit tests in `apps/client/src/home/home.test.ts`;
  - the stories `Home/Page` and `Search/Screen`.
