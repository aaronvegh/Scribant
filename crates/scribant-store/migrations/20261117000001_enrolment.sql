-- Phase 0 step 6: the org signing key, enrolment codes and revocation (spec 2.3, 5.2, 5.3, 6.5,
-- 10.3; decision 0011).

-- The key each org signs with, which clients pin at enrolment (spec 5.2). The server seals the
-- private key with the instance master key (spec 6.5) before it is stored, so the database
-- never holds it in the clear. One key per org until rotation arrives.
CREATE TABLE org_signing_keys (
    org_id     uuid        PRIMARY KEY REFERENCES orgs (id),
    -- A P-256 point in uncompressed SEC1 form.
    public_key bytea       NOT NULL CHECK (length(public_key) = 65 AND get_byte(public_key, 0) = 4),
    sealed_key bytea       NOT NULL CHECK (length(sealed_key) > 0),
    created_at timestamptz NOT NULL
);
ALTER TABLE org_signing_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_signing_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON org_signing_keys USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- Single-use enrolment codes (spec 5.3, 10.3). Only a hash of each code is kept. A code is
-- spent when a device enrols with it, and withdrawn when a newer code is issued for the same
-- user or the user is disabled.
CREATE TABLE enrolment_codes (
    org_id       uuid        NOT NULL REFERENCES orgs (id),
    id           uuid        NOT NULL,
    user_id      uuid        NOT NULL,
    user_kind    text        NOT NULL DEFAULT 'user' CHECK (user_kind = 'user'),
    code_hash    bytea       NOT NULL CHECK (length(code_hash) = 32),
    issued_at    timestamptz NOT NULL,
    issued_by    uuid,
    expires_at   timestamptz NOT NULL CHECK (expires_at > issued_at),
    used_at      timestamptz,
    device_id    uuid,
    withdrawn_at timestamptz,
    PRIMARY KEY (org_id, id),
    UNIQUE (org_id, code_hash),
    FOREIGN KEY (org_id, user_id, user_kind) REFERENCES principals (org_id, id, kind),
    FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id),
    CHECK ((used_at IS NULL) = (device_id IS NULL)),
    CHECK (used_at IS NULL OR withdrawn_at IS NULL)
);
CREATE INDEX enrolment_codes_user ON enrolment_codes (org_id, user_id);
ALTER TABLE enrolment_codes ENABLE ROW LEVEL SECURITY;
ALTER TABLE enrolment_codes FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON enrolment_codes USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- Revocation (spec 5.3). A revoked device never becomes active again: its user enrols a new
-- device, with a new key.
ALTER TABLE devices ADD COLUMN revoked_at timestamptz;
ALTER TABLE devices ADD COLUMN revoked_by uuid;
ALTER TABLE devices ADD CHECK ((state = 'revoked') = (revoked_at IS NOT NULL));
-- A key enrols once. The same key arriving again, under any user, is refused.
ALTER TABLE devices ADD UNIQUE (org_id, public_key);
