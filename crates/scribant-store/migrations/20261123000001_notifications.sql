-- Notifications (spec 8.6, decision 0033). A notification is a private annotation of kind
-- `coldline.notification`; this finds old ones for the daily purge.
CREATE INDEX annotations_notifications ON annotations (org_id, set_at)
    WHERE kind = 'coldline.notification';

-- Each org's daily purge. Row-level security would hide every org from this migration, so it is
-- lifted for the copy only, as in the sync migration.
SELECT set_config('coldline.jobs', 'worker', true);
ALTER TABLE orgs NO FORCE ROW LEVEL SECURITY;
INSERT INTO jobs (id, org_id, kind, run_at) SELECT uuidv7(), id, 'purge_notifications', now() FROM orgs;
ALTER TABLE orgs FORCE ROW LEVEL SECURITY;
SELECT set_config('coldline.jobs', '', true);
