-- The background job queue (spec 6.4, decision 0026).
--
-- A job is claimed with FOR UPDATE SKIP LOCKED and held by a lease: the worker that claims it
-- stamps it with a random lease id and a time the lease runs out. Finishing or failing names
-- the lease, so a worker whose lease ran out, and whose job another worker took over, changes
-- nothing. Jobs run at least once, so every handler is safe to run twice.
--
-- A job belongs to one org, or to the instance (org_id NULL) for work such as dropping old
-- event partitions. Rows hold a kind and ids, never content.

-- Whether this transaction is the job worker's, which sees jobs of every org. Set only by the
-- store, inside its job functions (decision 0026).
CREATE FUNCTION coldline_job_worker() RETURNS boolean
    LANGUAGE sql STABLE
    AS $$ SELECT coalesce(current_setting('coldline.jobs', true), '') = 'worker' $$;

CREATE TABLE jobs (
    id           uuid        PRIMARY KEY,
    org_id       uuid        REFERENCES orgs (id),
    kind         text        NOT NULL CHECK (kind <> '' AND length(kind) <= 64),
    -- Names the job within its org and kind, so that the same work is queued once: a grant's
    -- id for its lapse, empty for an org's recurring jobs.
    key          text        NOT NULL DEFAULT '' CHECK (length(key) <= 200),
    payload      jsonb       NOT NULL DEFAULT '{}',
    run_at       timestamptz NOT NULL,
    -- Claims so far, including one in progress. A job is parked after 10.
    attempts     integer     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    parked       boolean     NOT NULL DEFAULT false,
    lease        uuid,
    leased_until timestamptz,
    -- The last failure, as the handler's error: ids and kinds, never content (spec 6.12).
    last_error   text        CHECK (length(last_error) <= 2000),
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((lease IS NULL) = (leased_until IS NULL)),
    CHECK (NOT (parked AND lease IS NOT NULL)),
    UNIQUE NULLS NOT DISTINCT (org_id, kind, key)
);

CREATE INDEX jobs_due ON jobs (run_at, id) WHERE NOT parked;
CREATE INDEX jobs_parked ON jobs (org_id) WHERE parked;

ALTER TABLE jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE jobs FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON jobs USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
CREATE POLICY worker ON jobs USING (coldline_job_worker()) WITH CHECK (coldline_job_worker());

-- Drops the event partitions for days before `before` (UTC), which enforces the event log's
-- window (spec 6.3). Returns how many it dropped. Safe to run twice.
CREATE FUNCTION coldline_drop_event_partitions(before date) RETURNS integer
    LANGUAGE plpgsql
    AS $$
    DECLARE
        part    record;
        dropped integer := 0;
    BEGIN
        PERFORM pg_advisory_xact_lock(hashtext('coldline_event_partitions'));
        FOR part IN
            SELECT c.relname AS name
            FROM pg_inherits i
            JOIN pg_class c ON c.oid = i.inhrelid
            WHERE i.inhparent = 'events'::regclass
              AND CASE WHEN c.relname ~ '^events_[0-9]{8}$'
                       THEN to_date(substr(c.relname, 8), 'YYYYMMDD') < before
                       ELSE false END
        LOOP
            EXECUTE format('DROP TABLE %I', part.name);
            dropped := dropped + 1;
        END LOOP;
        RETURN dropped;
    END
    $$;

-- The instance's recurring job. Each org's recurring jobs are queued when the org is created;
-- no org exists before this migration outside tests.
SELECT set_config('coldline.jobs', 'worker', true);
INSERT INTO jobs (id, org_id, kind, run_at) VALUES (uuidv7(), NULL, 'drop_event_partitions', now());
SELECT set_config('coldline.jobs', '', true);
