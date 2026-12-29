-- Each object's ancestors, a row for each, kept by the triggers below (decision 0185).
--
-- "Everything below these" was `path && $1` or `path @> ARRAY[$1]`, which the GIN index on
-- `path` serves. Under row-level security PostgreSQL uses an index for a condition only if its
-- operator is leakproof, and the array operators are not, so each such query read every object
-- in the org. Found here by equality, which is leakproof, the same question reads only what is
-- below.
CREATE TABLE object_ancestors (
    org_id      uuid NOT NULL,
    ancestor_id uuid NOT NULL,
    object_id   uuid NOT NULL,
    PRIMARY KEY (org_id, ancestor_id, object_id),
    FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id) ON DELETE CASCADE
);
-- For the cascade, and for a move, which replaces an object's rows.
CREATE INDEX object_ancestors_object ON object_ancestors (org_id, object_id);
ALTER TABLE object_ancestors ENABLE ROW LEVEL SECURITY;
ALTER TABLE object_ancestors FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON object_ancestors USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- A new object's ancestors are its path; a moved one's change to its new path. An object's id
-- and org never change, and purging it removes its rows by the cascade.
CREATE FUNCTION coldline_object_ancestors() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        DELETE FROM object_ancestors
        WHERE org_id = NEW.org_id AND object_id = NEW.id AND ancestor_id <> ALL (NEW.path);
        INSERT INTO object_ancestors (org_id, ancestor_id, object_id)
        SELECT NEW.org_id, a.id, NEW.id FROM unnest(NEW.path) AS a(id) WHERE a.id <> ALL (OLD.path);
    ELSE
        INSERT INTO object_ancestors (org_id, ancestor_id, object_id)
        SELECT NEW.org_id, a.id, NEW.id FROM unnest(NEW.path) AS a(id);
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER object_ancestors_added AFTER INSERT ON objects
    FOR EACH ROW EXECUTE FUNCTION coldline_object_ancestors();
CREATE TRIGGER object_ancestors_moved AFTER UPDATE OF path ON objects
    FOR EACH ROW WHEN (OLD.path IS DISTINCT FROM NEW.path) EXECUTE FUNCTION coldline_object_ancestors();

-- Every org's objects so far: row-level security is lifted for the copy only, as in the sync
-- migration.
ALTER TABLE objects NO FORCE ROW LEVEL SECURITY;
ALTER TABLE object_ancestors NO FORCE ROW LEVEL SECURITY;
INSERT INTO object_ancestors (org_id, ancestor_id, object_id)
SELECT o.org_id, a.id, o.id FROM objects o CROSS JOIN LATERAL unnest(o.path) AS a(id);
ALTER TABLE object_ancestors FORCE ROW LEVEL SECURITY;
ALTER TABLE objects FORCE ROW LEVEL SECURITY;
