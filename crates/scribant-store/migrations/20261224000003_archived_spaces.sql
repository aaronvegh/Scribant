-- Archiving a space (spec 10.1): a space has a lifecycle, active or archived, as a channel
-- has. Spaces made before it are active.
UPDATE objects SET lifecycle_state = 'active'
WHERE type_name = 'coldline.space' AND lifecycle_state IS NULL;

-- Every write asks which spaces are archived, and there are few.
CREATE INDEX objects_archived_spaces ON objects (org_id)
WHERE type_name = 'coldline.space' AND lifecycle_state = 'archived';
