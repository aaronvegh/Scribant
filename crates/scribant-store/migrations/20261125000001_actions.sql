-- App actions' results, kept so that an action sent again after a lost reply is not run twice
-- (spec 5.7, decision 0053). A row with no result claims the id while the action runs.
CREATE TABLE action_results (
    org_id    uuid        NOT NULL REFERENCES orgs (id),
    action_id uuid        NOT NULL,
    actor     uuid        NOT NULL,
    at        timestamptz NOT NULL,
    result    jsonb,
    PRIMARY KEY (org_id, action_id)
);
CREATE INDEX action_results_at ON action_results (at);
ALTER TABLE action_results ENABLE ROW LEVEL SECURITY;
ALTER TABLE action_results FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON action_results USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
