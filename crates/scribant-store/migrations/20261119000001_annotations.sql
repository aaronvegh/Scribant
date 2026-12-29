-- Phase 1 step 3: annotations, small records attached to an object with no permissions of their
-- own (spec 8.1, decision 0028).
--
-- An annotation is identified by its object, kind, holder (NULL for a kind with one per
-- object) and key, so that setting it again replaces it. Shared annotations are seen by
-- everyone who can view the object; private ones by their holder alone. Every change is an
-- event on the object, and an event about a private annotation names its holder, so that it is
-- delivered to nobody else.

-- Kinds of annotation registered in an org at run time, beside types. Built-in kinds live in
-- code, not here. A kind is registered once; a changed kind needs a new name.
CREATE TABLE annotation_kinds (
    org_id        uuid        NOT NULL REFERENCES orgs (id),
    name          text        NOT NULL,
    owner         text        NOT NULL,
    declaration   jsonb       NOT NULL,
    registered_at timestamptz NOT NULL,
    registered_by uuid        NOT NULL,
    seq           bigint      GENERATED ALWAYS AS IDENTITY,
    PRIMARY KEY (org_id, name)
);

CREATE TABLE annotations (
    org_id    uuid        NOT NULL,
    id        uuid        NOT NULL,
    object_id uuid        NOT NULL,
    -- Checked by the store against the registry: built-in kinds are in code, not in
    -- annotation_kinds, so a foreign key cannot cover them.
    kind      text        NOT NULL,
    holder    uuid,
    key       text        NOT NULL DEFAULT '' CHECK (length(key) <= 256),
    shared    boolean     NOT NULL,
    value     jsonb       NOT NULL,
    version   bigint      NOT NULL CHECK (version >= 1),
    set_at    timestamptz NOT NULL,
    set_by    uuid        NOT NULL,
    PRIMARY KEY (org_id, id),
    CONSTRAINT annotations_identity UNIQUE NULLS NOT DISTINCT (org_id, object_id, kind, holder, key),
    -- Purging an object takes its annotations with it.
    FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id) ON DELETE CASCADE,
    -- Only a kind with one per object has no holder, and such a kind is shared.
    CHECK (shared OR holder IS NOT NULL)
);

CREATE INDEX annotations_object ON annotations (org_id, object_id);

ALTER TABLE annotation_kinds ENABLE ROW LEVEL SECURITY;
ALTER TABLE annotation_kinds FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON annotation_kinds USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE annotations ENABLE ROW LEVEL SECURITY;
ALTER TABLE annotations FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON annotations USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- An event about an annotation names it, and, for a private one, its holder: the only person
-- it is delivered to. The event's object is the annotated object.
ALTER TABLE events ADD COLUMN annotation_id uuid;
ALTER TABLE events ADD COLUMN private_to uuid;
ALTER TABLE events ADD CONSTRAINT events_private_annotation CHECK (private_to IS NULL OR annotation_id IS NOT NULL);
