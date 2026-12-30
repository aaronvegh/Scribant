-- An org's main address (spec 5.2, decision 0199): the one of its host names that every device is
-- told to use, and that its mail domains' records name. The others still answer, for devices
-- that have not moved.
ALTER TABLE org_hosts ADD COLUMN main boolean NOT NULL DEFAULT false;

-- The host name each device last signed in at, so that an old one is taken away only once
-- nobody uses it.
ALTER TABLE devices ADD COLUMN host text;

-- Every org so far was made with one host name, which its devices use. Row-level security would
-- hide them from this migration, so it is lifted for the change only.
ALTER TABLE org_hosts NO FORCE ROW LEVEL SECURITY;
ALTER TABLE devices NO FORCE ROW LEVEL SECURITY;
UPDATE org_hosts h SET main = true
    WHERE host = (SELECT min(host) FROM org_hosts o WHERE o.org_id = h.org_id);
UPDATE devices d SET host = (SELECT host FROM org_hosts h WHERE h.org_id = d.org_id AND h.main);
ALTER TABLE org_hosts FORCE ROW LEVEL SECURITY;
ALTER TABLE devices FORCE ROW LEVEL SECURITY;

CREATE UNIQUE INDEX org_hosts_main ON org_hosts (org_id) WHERE main;
