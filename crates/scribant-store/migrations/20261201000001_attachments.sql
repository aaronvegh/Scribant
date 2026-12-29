-- Attachments in Chat and Mail (spec 4.5, decision 0076).

-- The org's Attachments container, which holds files uploaded to be attached. The store makes
-- it the first time it is asked for, as it does the Direct and Mail containers.
ALTER TABLE orgs ADD COLUMN attachments_id uuid UNIQUE;
ALTER TABLE orgs ADD FOREIGN KEY (id, attachments_id) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;

-- The id the client chose for a new file, which the file is made with when its upload
-- finishes: so a message can name its files before they arrive. Only for a new file, and only
-- one upload at a time may claim an id.
ALTER TABLE uploads ADD COLUMN new_file_id uuid;
ALTER TABLE uploads ADD CONSTRAINT uploads_new_file_for_new_files CHECK (new_file_id IS NULL OR parent_id IS NOT NULL);
CREATE UNIQUE INDEX uploads_new_file_id ON uploads (org_id, new_file_id) WHERE new_file_id IS NOT NULL;
