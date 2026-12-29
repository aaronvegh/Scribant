-- External link previews (spec 8.1, decision 0055). The org may turn them off (spec 10.2); on
-- by default.
ALTER TABLE orgs ADD COLUMN external_previews boolean NOT NULL DEFAULT true;

-- What the server fetched for each address, shared by the org's members: the preview, or none
-- for an address with nothing to show, and its image, re-encoded. Pruned after seven days.
CREATE TABLE link_previews (
    org_id     uuid        NOT NULL REFERENCES orgs (id),
    url        text        NOT NULL CHECK (length(url) <= 2048),
    fetched_at timestamptz NOT NULL,
    preview    jsonb,
    image      bytea,
    PRIMARY KEY (org_id, url)
);
CREATE INDEX link_previews_fetched_at ON link_previews (fetched_at);
ALTER TABLE link_previews ENABLE ROW LEVEL SECURITY;
ALTER TABLE link_previews FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON link_previews USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
