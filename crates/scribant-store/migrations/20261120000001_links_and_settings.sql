-- Phase 1 step 4: links between objects, and plugins' settings (spec 4.5, 7.3, decision 0029).

-- Typed, directed edges between two objects of one org. They carry relationships, never
-- access. Purging either end removes the link.
CREATE TABLE links (
    org_id     uuid        NOT NULL,
    source_id  uuid        NOT NULL,
    target_id  uuid        NOT NULL,
    link_type  text        NOT NULL CHECK (link_type IN ('references', 'attachment', 'reply_to', 'relates_to', 'duplicate_of')),
    created_at timestamptz NOT NULL,
    created_by uuid        NOT NULL,
    PRIMARY KEY (org_id, source_id, target_id, link_type),
    FOREIGN KEY (org_id, source_id) REFERENCES objects (org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, target_id) REFERENCES objects (org_id, id) ON DELETE CASCADE,
    CHECK (source_id <> target_id)
);

-- Backlinks: what links here.
CREATE INDEX links_target ON links (org_id, target_id);

ALTER TABLE links ENABLE ROW LEVEL SECURITY;
ALTER TABLE links FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON links USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- Each plugin's small key-value store for its configuration, per org (spec 7.3). A secret
-- value is stored sealed by the server with the instance master key, never in clear.
CREATE TABLE plugin_settings (
    org_id     uuid        NOT NULL REFERENCES orgs (id),
    plugin     text        NOT NULL,
    key        text        NOT NULL CHECK (length(key) BETWEEN 1 AND 128),
    value      jsonb,
    sealed     bytea,
    updated_at timestamptz NOT NULL,
    updated_by uuid        NOT NULL,
    PRIMARY KEY (org_id, plugin, key),
    CHECK (num_nonnulls(value, sealed) = 1)
);

ALTER TABLE plugin_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE plugin_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON plugin_settings USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
