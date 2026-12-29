-- Mail coming in (spec 6.8, decision 0098): which org each verified mail domain belongs to,
-- readable across the instance, since the SMTP gateway routes a message by its recipient's
-- domain before any org is known. Like `org_hosts`, every row is readable and rows are written
-- only inside their own org. A trigger keeps it to the verified domains of `mail_domains`,
-- whose own rows stay private to their org.
CREATE TABLE mail_routes (
    name   text PRIMARY KEY CHECK (name <> '' AND length(name) <= 253 AND name = lower(name)),
    org_id uuid NOT NULL REFERENCES orgs (id)
);
ALTER TABLE mail_routes ENABLE ROW LEVEL SECURITY;
ALTER TABLE mail_routes FORCE ROW LEVEL SECURITY;
CREATE POLICY lookup ON mail_routes FOR SELECT USING (true);
CREATE POLICY org_isolation_insert ON mail_routes FOR INSERT WITH CHECK (org_id = coldline_current_org());
CREATE POLICY org_isolation_update ON mail_routes FOR UPDATE USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
CREATE POLICY org_isolation_delete ON mail_routes FOR DELETE USING (org_id = coldline_current_org());

CREATE FUNCTION coldline_mail_route() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP IN ('UPDATE', 'DELETE') THEN
        DELETE FROM mail_routes WHERE name = OLD.name AND org_id = OLD.org_id;
    END IF;
    IF TG_OP IN ('INSERT', 'UPDATE') AND NEW.verified_at IS NOT NULL THEN
        INSERT INTO mail_routes (name, org_id) VALUES (NEW.name, NEW.org_id);
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER mail_routes AFTER INSERT OR DELETE OR UPDATE OF name, org_id, verified_at
    ON mail_domains FOR EACH ROW EXECUTE FUNCTION coldline_mail_route();

-- Domains verified already. Row-level security would hide every org from this migration, so it
-- is lifted for the copy only.
ALTER TABLE mail_domains NO FORCE ROW LEVEL SECURITY;
ALTER TABLE mail_routes NO FORCE ROW LEVEL SECURITY;
INSERT INTO mail_routes (name, org_id) SELECT name, org_id FROM mail_domains WHERE verified_at IS NOT NULL;
ALTER TABLE mail_domains FORCE ROW LEVEL SECURITY;
ALTER TABLE mail_routes FORCE ROW LEVEL SECURITY;

-- Mail found by its Message-ID, for threading (decision 0098).
CREATE INDEX object_fields_message_id ON object_fields (org_id, text_value) WHERE field = 'message_id';
