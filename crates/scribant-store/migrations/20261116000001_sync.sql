-- Phase 0 step 5: devices, mutations, and host names (spec 4.2, 5.2, 5.3, 5.7, 6.3; decision
-- 0010).

-- Clients choose the ids of the objects they create (spec 5.7), so an id is unique within its
-- org only. Keys that contained an object id alone now contain the org too, so a collision with
-- another org's object can neither fail nor reveal that the object exists.
-- The key on (org_id, id) already existed for the foreign keys; it becomes the primary key, and
-- the foreign keys are made again against it, exactly as they were.
ALTER TABLE objects DROP CONSTRAINT objects_pkey;
ALTER TABLE objects DROP CONSTRAINT objects_org_id_id_key CASCADE;
ALTER TABLE objects ADD PRIMARY KEY (org_id, id);
ALTER TABLE objects ADD FOREIGN KEY (org_id, parent_id) REFERENCES objects (org_id, id);
ALTER TABLE objects ADD FOREIGN KEY (org_id, acl_root) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE orgs ADD FOREIGN KEY (id, root_id) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE object_fields ADD FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id) ON DELETE CASCADE;
ALTER TABLE object_versions ADD FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id);
ALTER TABLE grants ADD FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id);
ALTER TABLE access_entries ADD FOREIGN KEY (org_id, boundary_id) REFERENCES objects (org_id, id);
ALTER TABLE grants DROP CONSTRAINT grants_object_id_principal_id_role_key;
ALTER TABLE grants ADD UNIQUE (org_id, object_id, principal_id, role);

-- The host names an org is reached at (spec 5.2). Sign-in starts from the host name, before any
-- org is known, so every row is readable; host names are public. Rows are written only inside
-- their own org.
CREATE TABLE org_hosts (
    host   text PRIMARY KEY CHECK (host <> '' AND length(host) <= 253 AND host = lower(host)),
    org_id uuid NOT NULL REFERENCES orgs (id)
);
ALTER TABLE org_hosts ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_hosts FORCE ROW LEVEL SECURITY;
CREATE POLICY lookup ON org_hosts FOR SELECT USING (true);
CREATE POLICY org_isolation_insert ON org_hosts FOR INSERT WITH CHECK (org_id = coldline_current_org());
CREATE POLICY org_isolation_update ON org_hosts FOR UPDATE USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
CREATE POLICY org_isolation_delete ON org_hosts FOR DELETE USING (org_id = coldline_current_org());

-- Move existing host names across. Row-level security would hide every org from this
-- migration, so it is lifted for the copy only.
ALTER TABLE orgs NO FORCE ROW LEVEL SECURITY;
ALTER TABLE org_hosts NO FORCE ROW LEVEL SECURITY;
INSERT INTO org_hosts (host, org_id) SELECT lower(host), id FROM orgs;
ALTER TABLE orgs FORCE ROW LEVEL SECURITY;
ALTER TABLE org_hosts FORCE ROW LEVEL SECURITY;
ALTER TABLE orgs DROP COLUMN host;

-- Enrolled devices (spec 2.3, 5.3, 6.3). Enrolment codes arrive with enrolment (step 6).
CREATE TABLE devices (
    id           uuid        NOT NULL,
    org_id       uuid        NOT NULL REFERENCES orgs (id),
    user_id      uuid        NOT NULL,
    user_kind    text        NOT NULL DEFAULT 'user' CHECK (user_kind = 'user'),
    name         text        NOT NULL CHECK (name <> '' AND length(name) <= 200),
    platform     text        NOT NULL CHECK (platform IN ('macos', 'ios', 'ipados', 'windows', 'linux', 'android')),
    key_kind     text        NOT NULL CHECK (key_kind IN ('hardware', 'software')),
    -- A P-256 point in uncompressed SEC1 form.
    public_key   bytea       NOT NULL CHECK (length(public_key) = 65 AND get_byte(public_key, 0) = 4),
    attestation  bytea,
    state        text        NOT NULL CHECK (state IN ('pending', 'active', 'revoked')),
    added_at     timestamptz NOT NULL,
    added_by     uuid,
    last_seen_at timestamptz,
    PRIMARY KEY (org_id, id),
    FOREIGN KEY (org_id, user_id, user_kind) REFERENCES principals (org_id, id, kind)
);
CREATE INDEX devices_user ON devices (org_id, user_id);
ALTER TABLE devices ENABLE ROW LEVEL SECURITY;
ALTER TABLE devices FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON devices USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- One result per mutation id, kept 7 days so a resend returns the original result (spec 5.7).
-- A job removes older rows once the job queue exists.
CREATE TABLE mutation_results (
    org_id      uuid        NOT NULL REFERENCES orgs (id),
    mutation_id uuid        NOT NULL,
    actor       uuid        NOT NULL,
    at          timestamptz NOT NULL,
    result      jsonb       NOT NULL,
    PRIMARY KEY (org_id, mutation_id)
);
CREATE INDEX mutation_results_at ON mutation_results (at);
ALTER TABLE mutation_results ENABLE ROW LEVEL SECURITY;
ALTER TABLE mutation_results FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON mutation_results USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- The properties each new version changed, such as `body.title`, `parent` or `state`, so that
-- a mutation conflicts only when a property it changes has changed since its base version
-- (spec 5.7, decision 0010). NULL for events that make no new version.
ALTER TABLE events ADD COLUMN properties text[];
CREATE INDEX events_object_version ON events (org_id, object_id, version) WHERE properties IS NOT NULL;
