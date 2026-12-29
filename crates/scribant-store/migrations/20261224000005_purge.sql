-- Emptying the trash (spec 4.7, 10.2): what has been trashed for longer than the org's trash
-- period is purged. Its body, its history and its files are destroyed, and a tombstone is
-- left: the row, with who trashed it and when, and when it was purged.
ALTER TABLE orgs ADD COLUMN trash_days integer NOT NULL DEFAULT 30 CHECK (trash_days IN (7, 30, 90));

-- Wiping a device that has not connected (spec 5.11, 10.2): after this many days away a
-- device deletes what it holds of the org. NULL is never.
ALTER TABLE orgs ADD COLUMN wipe_days integer DEFAULT 30 CHECK (wipe_days IN (30, 60, 90));

ALTER TABLE objects ADD COLUMN purged_at timestamptz;

-- A trashed object says who trashed it, when, and with what; a purged one keeps saying so, and
-- says when it was purged; a live one says none of it. The check there was allowed only the
-- first two.
DO $$
DECLARE
    old text;
BEGIN
    SELECT conname INTO STRICT old FROM pg_constraint
    WHERE conrelid = 'objects'::regclass AND contype = 'c'
      AND pg_get_constraintdef(oid) LIKE '%trash_root IS NOT NULL%';
    EXECUTE format('ALTER TABLE objects DROP CONSTRAINT %I', old);
END $$;
ALTER TABLE objects ADD CONSTRAINT objects_trash CHECK (
    (state = 'live' AND trashed_at IS NULL AND trashed_by IS NULL AND trash_root IS NULL AND purged_at IS NULL)
    OR (state = 'trashed' AND trashed_at IS NOT NULL AND trashed_by IS NOT NULL AND trash_root IS NOT NULL AND purged_at IS NULL)
    OR (state = 'purged' AND trashed_at IS NOT NULL AND trashed_by IS NOT NULL AND trash_root IS NOT NULL AND purged_at IS NOT NULL)
);

-- What was trashed itself, oldest first: where the purge looks for what is due.
CREATE INDEX objects_trash_due ON objects (org_id, trashed_at) WHERE state = 'trashed' AND trash_root = id;

-- Each org's purge, every hour. Row-level security would hide every org from this migration,
-- so it is lifted for these statements only, as in the notifications migration.
SELECT set_config('coldline.jobs', 'worker', true);
ALTER TABLE orgs NO FORCE ROW LEVEL SECURITY;
-- An org there already wipes no device until someone who runs it says so: its devices were
-- never told they could be, and some have been away longer than a new org's 30 days.
UPDATE orgs SET wipe_days = NULL;
INSERT INTO jobs (id, org_id, kind, run_at) SELECT uuidv7(), id, 'purge_trash', now() FROM orgs;
ALTER TABLE orgs FORCE ROW LEVEL SECURITY;
SELECT set_config('coldline.jobs', '', true);
