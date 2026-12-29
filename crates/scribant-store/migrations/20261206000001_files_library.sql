-- Phase 2 step 12: files (spec 8.4, decision 0109).
--
-- Each member's My files, made the first time they ask for it, and kept here so that two
-- requests at once make one.
ALTER TABLE users ADD COLUMN my_files uuid;
ALTER TABLE users ADD CONSTRAINT users_my_files
    FOREIGN KEY (org_id, my_files) REFERENCES objects (org_id, id);
CREATE UNIQUE INDEX users_my_files_once ON users (my_files) WHERE my_files IS NOT NULL;

-- A version made by restoring an earlier one names it.
ALTER TABLE file_versions ADD COLUMN restored_from integer CHECK (restored_from >= 1);
