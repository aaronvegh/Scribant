---
title: Audit
lead: The audit log records what was done in your organisation, who did it and when. No row can be changed or deleted, and the server can prove it.
---

## What is recorded

- People, roles and groups: invitations, changes of role, people who were disabled or offboarded.
- Codes and devices: each code that was made, each device that joined, each sign-in that was refused.
- Sharing: access that was given or taken away.
- The trash: what was moved there, and what was deleted for good.
- Reads: documents and files that were opened.
- Changes of policy.
- Emergency access: each request, and everything that was done under it.
- Exports of the audit log.
- Backups and jobs.
- Mail domains and addresses.

Owners, Admins and Auditors read the log. An Auditor sees no other area of Admin.

## Read the log

Open **Admin**, then **Audit**. The newest rows are first. Each row shows **When**, **Who**, and **What, and on What**.

A row that was done under emergency access has a red **Emergency access** mark.

To narrow the list:

- choose a person from **Who**;
- choose an action from **What**;
- type words in the search field.

Click a row to see all of it: who, the action, the object, the row's number and its hash, and what was recorded with it.

![Audit, in Admin on the iPad. The top of the list says that the chain is unbroken. One row is open, with who did it, the action, the row's number and its hash.](ipad-admin-audit.png "Audit, in Admin on the iPad")

## Make sure that the log is whole

Each row holds a hash of the row before it. This makes a chain: if someone changes or deletes a row, the chain breaks at that row.

The top of the page shows the last check: "Unbroken", with the number of rows and the time. Click **Check Now** to walk the chain again.

If the page says that the chain is broken at a row, the log was changed outside {{name}}. Treat this as a security problem. Keep a backup from before that time, and find out who had access to the database.

## Export the log

1. Narrow the list to what you need, or leave it whole.
2. On the Mac, click **Export…** and choose where to save the file. On the iPhone or the iPad, tap **Export**, then choose where it goes.

The file has one row on each line, oldest first, in JSON. The export is itself recorded in the log.
