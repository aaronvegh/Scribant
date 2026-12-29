-- Push in the app (spec 5.10, 10.2, decision 0144).

-- The org's switch for mobile push (spec 10.2): on by default. Off, no push is sent for anyone
-- in the org; notifications still sync and alert in the apps.
ALTER TABLE orgs ADD COLUMN mobile_push boolean NOT NULL DEFAULT true;

-- Each device's push token, at most one, which the device registers itself. Forgotten when the
-- device is revoked, when Apple says it is gone, or when the device registers none.
CREATE TABLE push_tokens (
    org_id      uuid        NOT NULL REFERENCES orgs (id),
    device_id   uuid        NOT NULL,
    -- Apple's token, as lower-case hex.
    token       text        NOT NULL CHECK (token ~ '^[0-9a-f]{64,200}$'),
    environment text        NOT NULL CHECK (environment IN ('production', 'development')),
    updated_at  timestamptz NOT NULL,
    PRIMARY KEY (org_id, device_id),
    FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id) ON DELETE CASCADE
);
ALTER TABLE push_tokens ENABLE ROW LEVEL SECURITY;
ALTER TABLE push_tokens FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON push_tokens USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- The instance's key for the push relay (decision 0143), one row, sealed with the master key.
-- It is no org's, so only the job worker, which sends pushes, reads or writes it.
CREATE TABLE push_identity (
    one           boolean     PRIMARY KEY DEFAULT true CHECK (one),
    sealed        bytea       NOT NULL,
    -- When the relay last accepted it, or never yet.
    registered_at timestamptz,
    created_at    timestamptz NOT NULL
);
ALTER TABLE push_identity ENABLE ROW LEVEL SECURITY;
ALTER TABLE push_identity FORCE ROW LEVEL SECURITY;
CREATE POLICY worker ON push_identity USING (coldline_job_worker()) WITH CHECK (coldline_job_worker());
