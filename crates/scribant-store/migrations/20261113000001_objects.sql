-- Phase 0 step 2: orgs, types, objects, indexed fields and history (spec 4.2 to 4.7, 6.3).
--
-- Every table carries org_id. Row-level security refuses rows from any org other than the one
-- named by the transaction setting `coldline.org_id` (spec 6.5). It is forced, so it applies to
-- the table owner too: the store's own role cannot read across orgs. The store refuses to run
-- as a superuser or a role with BYPASSRLS, which would skip these policies.
--
-- Later migrations follow expand-and-contract (spec 6.10).

-- The org for this transaction, or NULL when none is set (then every policy matches nothing).
CREATE FUNCTION coldline_current_org() RETURNS uuid
    LANGUAGE sql STABLE
    AS $$ SELECT NULLIF(current_setting('coldline.org_id', true), '')::uuid $$;

CREATE TABLE orgs (
    id         uuid        PRIMARY KEY,
    host       text        NOT NULL UNIQUE CHECK (host <> '' AND length(host) <= 253),
    root_id    uuid        NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Types registered in an org at run time (spec 4.4). Built-in types live in code, not here.
CREATE TABLE types (
    org_id        uuid        NOT NULL REFERENCES orgs (id),
    name          text        NOT NULL,
    version       integer     NOT NULL CHECK (version >= 1),
    owner         text        NOT NULL,
    declaration   jsonb       NOT NULL,
    registered_at timestamptz NOT NULL,
    registered_by uuid        NOT NULL,
    -- Registration order, so the registry can be rebuilt exactly as it was built.
    seq           bigint      GENERATED ALWAYS AS IDENTITY,
    PRIMARY KEY (org_id, name, version)
);

CREATE TABLE objects (
    id              uuid        PRIMARY KEY,
    org_id          uuid        NOT NULL REFERENCES orgs (id),
    type_name       text        NOT NULL,
    type_version    integer     NOT NULL CHECK (type_version >= 1),
    parent_id       uuid,
    -- Ancestor ids from the org root down to the parent (spec 6.4).
    path            uuid[]      NOT NULL,
    version         bigint      NOT NULL CHECK (version >= 1),
    created_at      timestamptz NOT NULL,
    created_by      uuid        NOT NULL,
    modified_at     timestamptz NOT NULL,
    modified_by     uuid        NOT NULL,
    owner           uuid        NOT NULL,
    inherits        boolean     NOT NULL DEFAULT true,
    retention_class text,
    classification  text,
    state           text        NOT NULL CHECK (state IN ('live', 'trashed', 'purged')),
    trashed_at      timestamptz,
    trashed_by      uuid,
    trash_root      uuid,
    lifecycle_state text,
    legal_hold      boolean     NOT NULL DEFAULT false,
    body            jsonb       NOT NULL CHECK (jsonb_typeof(body) = 'object'),

    UNIQUE (org_id, id),
    FOREIGN KEY (org_id, parent_id) REFERENCES objects (org_id, id),
    CHECK ((parent_id IS NULL) = (cardinality(path) = 0)),
    CHECK (cardinality(path) <= 32),
    CHECK (parent_id IS NULL OR path[cardinality(path)] = parent_id),
    CHECK ((state = 'trashed') = (trashed_at IS NOT NULL AND trashed_by IS NOT NULL AND trash_root IS NOT NULL))
);

-- Exactly one root per org.
CREATE UNIQUE INDEX objects_one_root ON objects (org_id) WHERE parent_id IS NULL;
CREATE INDEX objects_parent ON objects (org_id, parent_id);
CREATE INDEX objects_type_modified ON objects (org_id, type_name, modified_at);
-- "Is this object below that one?" for moves, trash and, later, event filtering (spec 6.4).
CREATE INDEX objects_path ON objects USING gin (path);
CREATE INDEX objects_trash_root ON objects (org_id, trash_root) WHERE trash_root IS NOT NULL;

ALTER TABLE orgs ADD FOREIGN KEY (id, root_id) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;

-- Fields declared `column = true`, one row per value, so plugin types need no DDL (spec 6.3).
CREATE TABLE object_fields (
    org_id      uuid    NOT NULL,
    object_id   uuid    NOT NULL,
    field       text    NOT NULL,
    text_value  text,
    number      numeric,
    bool_value  boolean,
    date_value  date,
    time_value  timestamptz,
    ref_value   uuid,
    PRIMARY KEY (org_id, object_id, field),
    FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id) ON DELETE CASCADE,
    CHECK (num_nonnulls(text_value, number, bool_value, date_value, time_value, ref_value) = 1)
);

CREATE INDEX object_fields_text ON object_fields (org_id, field, text_value) WHERE text_value IS NOT NULL;
CREATE INDEX object_fields_number ON object_fields (org_id, field, number) WHERE number IS NOT NULL;
CREATE INDEX object_fields_bool ON object_fields (org_id, field, bool_value) WHERE bool_value IS NOT NULL;
CREATE INDEX object_fields_date ON object_fields (org_id, field, date_value) WHERE date_value IS NOT NULL;
CREATE INDEX object_fields_time ON object_fields (org_id, field, time_value) WHERE time_value IS NOT NULL;
CREATE INDEX object_fields_ref ON object_fields (org_id, field, ref_value) WHERE ref_value IS NOT NULL;

-- History, as the type's `versioned` capability asks (spec 4.4, 4.6).
CREATE TABLE object_versions (
    org_id     uuid        NOT NULL,
    object_id  uuid        NOT NULL,
    version    bigint      NOT NULL,
    at         timestamptz NOT NULL,
    by         uuid        NOT NULL,
    change     text        NOT NULL CHECK (change IN ('create', 'update', 'move', 'trash', 'restore', 'transition')),
    -- What changed: {"field": {"old": ..., "new": ...}}.
    changes    jsonb       NOT NULL,
    -- The whole object after the change, for `versioned = "full"` types.
    snapshot   jsonb,
    PRIMARY KEY (org_id, object_id, version),
    FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id)
);

-- Org isolation (spec 6.5).
ALTER TABLE orgs ENABLE ROW LEVEL SECURITY;
ALTER TABLE orgs FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON orgs USING (id = coldline_current_org()) WITH CHECK (id = coldline_current_org());

ALTER TABLE types ENABLE ROW LEVEL SECURITY;
ALTER TABLE types FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON types USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE objects ENABLE ROW LEVEL SECURITY;
ALTER TABLE objects FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON objects USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE object_fields ENABLE ROW LEVEL SECURITY;
ALTER TABLE object_fields FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON object_fields USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE object_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE object_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON object_versions USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
