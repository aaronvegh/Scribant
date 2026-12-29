-- Two writers making the same day's event partition at once (spec 6.3). The
-- advisory lock serialises them, but the check after it can still read a catalog from before
-- the first writer committed: taking an advisory lock does not make PostgreSQL look at the
-- catalog again. So the second writer tried to create the partition again and failed with
-- duplicate_table, failing the write that asked for it. A partition another writer made is
-- now taken as made: it was made whole, with its row-level security, in that writer's
-- transaction.
CREATE OR REPLACE FUNCTION coldline_ensure_event_partition(day date) RETURNS void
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
        BEGIN
            EXECUTE format('CREATE TABLE %I PARTITION OF events FOR VALUES FROM (%L) TO (%L)', name, low, high);
        EXCEPTION WHEN duplicate_table THEN
            RETURN;
        END;
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY org_isolation ON %I USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org())', name);
    END
    $$;
