-- For an event about an annotation, its holder, private or shared, so that a change to one
-- of a user's own annotations reaches their own scope wherever its object is (decision 0184).
-- NULL for any other event, and for a kind with one per object.
ALTER TABLE events ADD COLUMN holder uuid;

-- What a user holds an annotation on, for their own scope's snapshot (decision 0184).
CREATE INDEX annotations_held ON annotations (org_id, holder, object_id) WHERE holder IS NOT NULL;

-- Docs' Shared with me (decision 0184) finds the actor's entries, and what they own.
CREATE INDEX access_entries_by_principal ON access_entries (principal_id, boundary_id);
CREATE INDEX objects_owner ON objects (owner, type_name) WHERE owner IS NOT NULL;
