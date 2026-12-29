# 0109: Files: folders, My files, versions restored, check-out and who has access

- **Date:** 2026-11-23
- **Status:** Decided. Aaron chose how check-out works (below); he left the other choices to Claude.
- **Spec sections:** 4.10, 5.9, 8.4
- **Follows:** [0031](0031-files.md), [0094](0094-docs-as-a-file-repository.md), [0107](0107-document-sessions-and-storage.md)

## Question

Phase 2 step 12 brings files. This record covers the first part, which needs no new service:

- folders, and every member's private My files;
- versions, with any version restored;
- the check-out lock;
- what the sharing dialog needs: everyone with access, and where their access comes from.

The second part is the sandboxed preview converter, with a record of its own. The step is done when a file's versions restore and a checked-out file refuses another person's upload.

Phase 1 left a file in a space, with every version's content kept (decision 0031). These questions stay open:

- **My files:** what is it, and how is it kept private?
- **Restoring:** does it rewind the file, or add to it?
- **Check-out:** spec 8.4 calls it "optional per folder", but the approved mockups show it on any file. What does it lock, and who can break it?
- **The sharing dialog:** how does a client learn where each person's access comes from, including from containers it may not see?

## Decision

### Folders and My files

- **`coldline.files.folder`** holds folders, files and documents. It sits in a space, in My files or in another folder. Its only field is `name`. Its access comes from where it is, unless a manager stops inheritance, as for any container (4.10).
- **Files and documents** may now sit in a space, in My files or in a folder.
- **`coldline.files.my_files`** is each member's own place:
  - It is a container in the org root, one per user, owned by them, inheriting nothing and holding no grants. So its owner sees it, and nobody else does.
  - What is in it is shared one item at a time, by a grant on that item. It shows up for the other person under Shared with me.
  - Its `user` is a system field, so nobody makes one through a create. The store makes it the first time its user asks (`Files.myFiles`) and keeps it in `users.my_files`. The user's row is locked, so two requests at once make one.
  - It is never moved, trashed, shared as a whole, given another owner or made to inherit (`StoreError::MyFiles`).
- **Folders are ordinary objects:** the client makes, renames and moves them through the outbox, so this works offline.

### Versions

- **`Files.versions(file)`** lists a file's versions, newest first, with:
  - each version's name, type, size and hash;
  - who made it, and when;
  - the version it restored, if it was made by a restore.

  It needs `view`.
- **`Files.restore(file, version)`** makes an earlier version current again, as a new version with that version's content.
  - The history keeps everything, including what was current before.
  - The file keeps its current name: restoring brings back content, not a rename.
  - The new version reuses the earlier one's blob and thumbnail, so nothing is uploaded or stored again.
  - It needs `edit` on a live file. It is refused for the current version, or for a version the file does not have.

### Check-out

**Aaron's answer: any file.** Anyone who may edit a file may check it out. No folder setting turns it on, as the approved mockups show. Spec 8.4's "optional per folder" now reads "optional".

- **Who holds a file** is shown in its body, in two system fields: `checked_out_by` and `checked_out_at`. Every client shows it from what it syncs, such as "Checked out by Priya Nair".
- **While someone holds it, nobody else adds a version** (`StoreError::CheckedOut`):
  - an upload of a new version is refused when it begins, and again when it finishes, so an upload begun before the check-out does not slip through;
  - a restore is refused.

  The holder adds versions as usual.
- **What stays open:** renaming and moving, because they do not change the content. The lock is about content that cannot be merged.
- **Checking in:** the holder checks the file in. So may anyone who may manage the file, for a holder who is away.
- **No expiry.** A lock that lapsed on its own would let someone overwrite work still in progress. A manager breaks a forgotten lock.
- Check-out, check-in and restore are decided on the server, so they need the device to be online.

### Who has access

- **`Objects.access(id)`** lists every grant that reaches the object:
  - those on each container it inherits from, outermost first, up to and including the first that does not inherit;
  - then its own.
- **Each grant names the object it is on.** The dialog can then say "From the space Platform", "From the folder Releases" or "Shared by Maya Chen, until Thu, Dec 31".
  - A container the reader cannot see is named only by its id. The dialog says it comes from elsewhere, without naming it.
  - `capped` marks a grant that a capping container holds to `view` and `comment`.
- **Rules:**
  - it needs `view`;
  - lapsed grants are left out;
  - a hidden field's grants are shown as `Objects.grants` shows them (decision 0030);
  - the owner holds everything besides, and is on the object itself.
- **The list is read from the access entries the store already keeps for each boundary** (4.14). So it is exactly what decides access, never a second calculation.

## Why

- **My files as its own type, not a space,** because a space is a team's place: it shows in everyone's tree, and members are added to it. My files belongs to one person, and sharing it whole would make it a space by another name. Making it on first use means no backfill for existing members.
- **Restoring adds a version,** because history is never rewritten (spec 8.4: "Full history is kept"). Another person may have the version that is being replaced open.
- **The check-out in the body, rather than a table of its own,** because every client then sees the lock with the file, offline too, through the sync it already does. The store still decides every upload and restore.
- **Access from the boundary's entries,** because the client cannot work this out itself. It may not hold the containers above, and access depends on boundaries and caps that only the store sees whole.

## Consequences

- New types: `coldline.files.folder` and `coldline.files.my_files`. The root may hold My files. Files and documents may sit in folders and My files. A file gains `checked_out_by` and `checked_out_at`.
- The store gains:
  - a migration, with `users.my_files` and `file_versions.restored_from`;
  - `my_files`, `file_versions`, `restore_file_version`, `check_out_file`, `check_in_file` and `who_has_access`;
  - `StoreError::MyFiles` and `StoreError::CheckedOut`.
- The protocol gains `Files.myFiles`, `versions`, `restore`, `checkOut` and `checkIn`, and `Objects.access`.
- The client core gains `my_files`, `create_folder`, `file_versions`, `restore_file_version`, `check_out_file`, `check_in_file` and `who_has_access`.
- Tests:
  - `coldline-files/tests/library.rs` covers My files and folders, versions and restore, check-out and who has access, against PostgreSQL;
  - `coldline-client-core/tests/library.rs` is the step's test, across two clients: a file's versions restore, and a checked-out file refuses another person's upload.
- **Leaving:** when someone leaves, spec 10.3 makes their My files read-only and lets an admin hand it to their successor. That comes with the admin console's leaving flow.
- **The Mac app** (step 14) shows all of this, after the approved mockups: the browser, Shared with me, the versions list, the check-out banner and the sharing dialog.
