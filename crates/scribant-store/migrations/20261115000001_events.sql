-- Phase 0 step 4: the per-org event sequence and the event log (spec 4.16, 5.6, 6.2 to 6.4;
-- decision 0009). The audit log lives in its own schema, owned by another role (audit/).

-- The last sequence number used in each org. Taken under the org's write lock.
ALTER TABLE orgs ADD COLUMN event_seq bigint NOT NULL DEFAULT 0 CHECK (event_seq >= 0);

-- One row per change. Rows hold what spec 4.16 lists, and the object's path; the envelope and
-- body are read when an event is delivered, so that filtering always uses current access.
CREATE TABLE events (
    org_id       uuid        NOT NULL,
    seq          bigint      NOT NULL CHECK (seq >= 1),
    at           timestamptz NOT NULL,
    kind         text        NOT NULL CHECK (kind <> ''),
    actor        uuid,
    -- The object changed, for object events.
    object_id    uuid,
    type_name    text,
    version      bigint,
    acl_root     uuid,
    path         uuid[],
    -- The person or group changed, for directory events.
    principal_id uuid,
    -- Whether the change may alter who can see what: below one object, or anywhere in the org.
    access       text        CHECK (access IN ('subtree', 'org')),
    PRIMARY KEY (org_id, seq, at),
    CHECK ((object_id IS NULL) = (type_name IS NULL)),
    CHECK (access IS DISTINCT FROM 'subtree' OR object_id IS NOT NULL)
) PARTITION BY RANGE (at);

CREATE INDEX events_org_seq ON events (org_id, seq);

ALTER TABLE events ENABLE ROW LEVEL SECURITY;
ALTER TABLE events FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON events USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- Creates the partition for one day (UTC) if it is missing, with the same org isolation. Old
-- partitions are dropped by a background job, which enforces the 30-day window (spec 6.3); it
-- arrives with the job queue.
CREATE FUNCTION coldline_ensure_event_partition(day date) RETURNS void
    LANGUAGE plpgsql
    AS $$
    DECLARE
        name text := format('events_%s', to_char(day, 'YYYYMMDD'));
        low  timestamptz := (day::timestamp AT TIME ZONE 'UTC');
        high timestamptz := ((day + 1)::timestamp AT TIME ZONE 'UTC');
    BEGIN
        IF to_regclass(name) IS NOT NULL THEN
            RETURN;
        END IF;
        PERFORM pg_advisory_xact_lock(hashtext('coldline_event_partitions'));
        IF to_regclass(name) IS NOT NULL THEN
            RETURN;
        END IF;
        EXECUTE format('CREATE TABLE %I PARTITION OF events FOR VALUES FROM (%L) TO (%L)', name, low, high);
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY org_isolation ON %I USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org())', name);
    END
    $$;
