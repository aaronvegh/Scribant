-- The audit log (spec 6.12, decision 0009), version 1.
--
-- Installed by an administrator's connection, never by the server's own role. Everything here
-- is owned by `coldline_audit`, a role that cannot log in. The server's role may only call
-- `audit.append`, which inserts one row and extends the org's hash chain; it cannot read,
-- change or delete audit rows, and it cannot grant itself the right to. The installer runs this
-- file with `SET LOCAL ROLE coldline_audit`, so every object below belongs to that role.

CREATE TABLE audit.log (
    org_id     uuid        NOT NULL,
    seq        bigint      NOT NULL CHECK (seq >= 1),
    at         timestamptz NOT NULL,
    actor      uuid,
    action     text        NOT NULL CHECK (action <> ''),
    object_id  uuid,
    details    jsonb       NOT NULL,
    -- The org event this row was written with, if any (spec 6.2).
    event_seq  bigint,
    prev_hash  bytea       NOT NULL CHECK (length(prev_hash) = 32),
    hash       bytea       NOT NULL CHECK (length(hash) = 32),
    PRIMARY KEY (org_id, seq)
);

-- The newest row of each org's chain, so that appending is one locked lookup.
CREATE TABLE audit.heads (
    org_id uuid   PRIMARY KEY,
    seq    bigint NOT NULL,
    hash   bytea  NOT NULL
);

-- The bytes a row's hash covers, after the previous row's hash. Fields are separated by the
-- ASCII unit separator, and times are whole microseconds since 1970, so the encoding does not
-- depend on any session setting.
CREATE FUNCTION audit.payload(
    p_org uuid, p_seq bigint, p_at timestamptz, p_actor uuid, p_action text, p_object uuid,
    p_details jsonb, p_event_seq bigint
) RETURNS bytea
    LANGUAGE sql IMMUTABLE
    SET search_path = pg_catalog
    AS $$
        SELECT convert_to(concat_ws(chr(31),
            p_org::text,
            p_seq::text,
            (extract(epoch FROM p_at) * 1000000)::bigint::text,
            coalesce(p_actor::text, ''),
            p_action,
            coalesce(p_object::text, ''),
            p_details::text,
            coalesce(p_event_seq::text, '')
        ), 'UTF8')
    $$;

-- Appends one row to an org's chain and returns its sequence number. The only way in.
CREATE FUNCTION audit.append(
    p_org uuid, p_actor uuid, p_action text, p_object uuid, p_details jsonb, p_event_seq bigint
) RETURNS bigint
    LANGUAGE plpgsql
    SECURITY DEFINER
    SET search_path = pg_catalog
    AS $$
    DECLARE
        v_seq  bigint;
        v_prev bytea;
        v_at   timestamptz := now();
        v_hash bytea;
    BEGIN
        IF p_org IS NULL OR p_action IS NULL OR p_details IS NULL THEN
            RAISE EXCEPTION 'audit.append: org, action and details are required';
        END IF;
        SELECT seq, hash INTO v_seq, v_prev FROM audit.heads WHERE org_id = p_org FOR UPDATE;
        IF NOT FOUND THEN
            v_seq := 0;
            v_prev := decode(repeat('00', 32), 'hex');
            INSERT INTO audit.heads (org_id, seq, hash) VALUES (p_org, 0, v_prev);
        END IF;
        v_seq := v_seq + 1;
        v_hash := sha256(v_prev || audit.payload(p_org, v_seq, v_at, p_actor, p_action, p_object, p_details, p_event_seq));
        INSERT INTO audit.log (org_id, seq, at, actor, action, object_id, details, event_seq, prev_hash, hash)
            VALUES (p_org, v_seq, v_at, p_actor, p_action, p_object, p_details, p_event_seq, v_prev, v_hash);
        UPDATE audit.heads SET seq = v_seq, hash = v_hash WHERE org_id = p_org;
        RETURN v_seq;
    END
    $$;

-- The first row of an org's chain that does not match its contents or its predecessor, or NULL
-- if the whole chain holds. For the Auditor (spec 4.11) and for tests; not granted to the server.
CREATE FUNCTION audit.verify(p_org uuid) RETURNS bigint
    LANGUAGE plpgsql STABLE
    SET search_path = pg_catalog
    AS $$
    DECLARE
        r      record;
        v_prev bytea := decode(repeat('00', 32), 'hex');
        v_next bigint := 1;
    BEGIN
        FOR r IN SELECT * FROM audit.log WHERE org_id = p_org ORDER BY seq LOOP
            IF r.seq <> v_next OR r.prev_hash <> v_prev
               OR r.hash <> sha256(v_prev || audit.payload(r.org_id, r.seq, r.at, r.actor, r.action, r.object_id, r.details, r.event_seq)) THEN
                RETURN r.seq;
            END IF;
            v_prev := r.hash;
            v_next := v_next + 1;
        END LOOP;
        IF EXISTS (SELECT 1 FROM audit.heads h WHERE h.org_id = p_org AND (h.seq <> v_next - 1 OR h.hash <> v_prev)) THEN
            RETURN v_next;
        END IF;
        RETURN NULL;
    END
    $$;

REVOKE ALL ON FUNCTION audit.payload(uuid, bigint, timestamptz, uuid, text, uuid, jsonb, bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION audit.append(uuid, uuid, text, uuid, jsonb, bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION audit.verify(uuid) FROM PUBLIC;
