-- Reading the audit log (spec 6.12, 10.1 "Audit", decision 0192), version 2.
--
-- The server's role still holds nothing on `audit.log`: it cannot change or delete a row, and
-- it reads only through the two functions here, which belong to `coldline_audit` and run as
-- it. `audit.read` gives one org's rows, newest first and a page at a time; `audit.checked`
-- walks one org's chain. The server calls them for an Owner, an Admin or an Auditor (spec
-- 4.11), and decides that itself, as it decides everything it reads.

CREATE INDEX log_actor ON audit.log (org_id, actor, seq);
CREATE INDEX log_object ON audit.log (org_id, object_id, seq);
CREATE INDEX log_at ON audit.log (org_id, at);

-- One org's rows before `p_before`, newest first, at most `p_limit` (1 to 1000) of them, that
-- every condition given allows: who did it, the action, what it was done to, when, and text
-- found in the action or its details. `p_text` is a LIKE pattern: its caller escapes it.
CREATE FUNCTION audit.read(
    p_org uuid, p_before bigint, p_limit integer, p_actor uuid, p_action text, p_object uuid,
    p_from timestamptz, p_to timestamptz, p_text text
) RETURNS TABLE (
    seq bigint, at timestamptz, actor uuid, action text, object_id uuid, details jsonb,
    event_seq bigint, hash bytea
)
    LANGUAGE sql STABLE
    SECURITY DEFINER
    SET search_path = pg_catalog
    AS $$
        SELECT l.seq, l.at, l.actor, l.action, l.object_id, l.details, l.event_seq, l.hash
        FROM audit.log l
        WHERE l.org_id = p_org
          AND (p_before IS NULL OR l.seq < p_before)
          AND (p_actor IS NULL OR l.actor = p_actor)
          AND (p_action IS NULL OR l.action = p_action)
          AND (p_object IS NULL OR l.object_id = p_object)
          AND (p_from IS NULL OR l.at >= p_from)
          AND (p_to IS NULL OR l.at < p_to)
          AND (p_text IS NULL OR l.action ILIKE p_text OR l.details::text ILIKE p_text)
        ORDER BY l.seq DESC
        LIMIT least(greatest(coalesce(p_limit, 100), 1), 1000)
    $$;

-- One org's chain, walked from its first row: how many rows it has, the hash of the newest,
-- and the first row that does not match its contents or its predecessor, NULL if all hold.
CREATE FUNCTION audit.checked(p_org uuid)
    RETURNS TABLE (rows bigint, head bytea, broken_at bigint)
    LANGUAGE sql STABLE
    SECURITY DEFINER
    SET search_path = pg_catalog
    AS $$
        SELECT coalesce((SELECT h.seq FROM audit.heads h WHERE h.org_id = p_org), 0),
               (SELECT h.hash FROM audit.heads h WHERE h.org_id = p_org),
               audit.verify(p_org)
    $$;

REVOKE ALL ON FUNCTION audit.read(uuid, bigint, integer, uuid, text, uuid, timestamptz, timestamptz, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION audit.checked(uuid) FROM PUBLIC;
