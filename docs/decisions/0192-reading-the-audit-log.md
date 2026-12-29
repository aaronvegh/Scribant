# 0192: The server reads the audit log through two functions

- **Date:** 2026-12-24
- **Status:** Decided by Claude, as a change to the architecture that step 10 of Phase 4 needs. Aaron delegates technical choices.
- **Spec sections:** 2.7, 4.11, 6.12, 10.1
- **Builds on:** [0009](0009-events-and-audit.md)

## Question

The console's Audit area lets an Owner, an Admin or an Auditor search the audit log, export it and check its hash chain. Since decision 0009 the server's database role could only append to the log: it could not read a row, and the store refuses to start if it can. How does the console read it?

## Decision

**The audit schema gets a second version**, installed as the first is, by `scribant install-audit` before the server starts. It adds two functions that belong to `coldline_audit` and run as it:

- `audit.read` gives one org's rows, newest first, at most 1000 at a time, filtered by who did it, the action, the object, the time and text in the action or its details.
- `audit.checked` walks one org's chain and gives its length, its newest hash and the first row that does not hold.

**The server's role may call them, and still holds nothing on the tables.** It cannot change or delete a row, grant itself anything, or own the schema, and the store still refuses to start if any of that is not so. `audit.verify` stays ungranted.

**Who may read is the server's decision**, as all access is: a new org action, reading the audit log, which Owners, Admins and Auditors hold (4.11). It is the first thing an Auditor can do. The calls are `Admin.auditLog` and `Admin.auditChain`; `scribant admin audit list`, `export` and `check` use them.

**An export is audited** (10.4): the first page of one writes `audit_exported` with what was asked for. Reading a page in the console is not, or the log would fill with its own reading.

**The newest hash is shown with a check.** Kept somewhere else, it lets an Auditor tell later that the log was not rewritten whole, which a chain that only agrees with itself cannot show.

## Why

- A function is the narrowest way in: the server gets rows of one org, a page at a time, and no statement of its own against the table.
- What is given up is that a compromised server could not read the log at all. The server holds every org's content already, and the log holds no content, so this protected little; that it cannot rewrite the log is what matters, and that stays.
- The alternative, a second database login for reading, would add a credential to keep and a second pool for one screen.

## Not done here

- Streaming to a SIEM, and sending each day's newest hash to the Auditor (6.12). The hash is there to copy; sending it comes with retention in Phase 8.
