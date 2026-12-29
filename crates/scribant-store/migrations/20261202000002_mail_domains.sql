-- Mail domains, their DKIM keys, and external addresses on them (spec 6.8, 8.3, 10.1).

-- An org's mail domains. A name belongs to one org on the whole instance, since mail coming
-- in is routed by its domain. `last_check` holds what the last check of its DNS records found;
-- `verified_at` is set when every record passed it, and cleared when one no longer does.
CREATE TABLE mail_domains (
    org_id      uuid        NOT NULL REFERENCES orgs (id),
    id          uuid        NOT NULL,
    name        text        NOT NULL UNIQUE CHECK (name <> '' AND length(name) <= 253 AND name = lower(name)),
    created_at  timestamptz NOT NULL,
    created_by  uuid        NOT NULL,
    checked_at  timestamptz,
    verified_at timestamptz,
    last_check  jsonb,
    PRIMARY KEY (org_id, id),
    CHECK (verified_at IS NULL OR checked_at IS NOT NULL)
);

-- Each domain's DKIM keys. The private key is sealed under the org key of `key_version`,
-- bound to the domain; the public key is the SubjectPublicKeyInfo published in DNS. One key
-- per domain is active; rotation adds a key with a new selector.
CREATE TABLE dkim_keys (
    org_id      uuid        NOT NULL,
    domain_id   uuid        NOT NULL,
    selector    text        NOT NULL CHECK (selector ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'),
    public_key  bytea       NOT NULL,
    sealed      bytea       NOT NULL,
    key_version integer     NOT NULL,
    created_at  timestamptz NOT NULL,
    active      boolean     NOT NULL,
    PRIMARY KEY (org_id, domain_id, selector),
    FOREIGN KEY (org_id, domain_id) REFERENCES mail_domains (org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, key_version) REFERENCES org_file_keys (org_id, version)
);

CREATE UNIQUE INDEX dkim_keys_active ON dkim_keys (org_id, domain_id) WHERE active;

-- External addresses: a local part on one of the org's domains, delivered to a mailbox.
CREATE TABLE mail_addresses (
    org_id     uuid        NOT NULL,
    domain_id  uuid        NOT NULL,
    local_part text        NOT NULL CHECK (local_part ~ '^[a-z0-9][a-z0-9._-]*$' AND length(local_part) <= 64),
    mailbox_id uuid        NOT NULL,
    created_at timestamptz NOT NULL,
    created_by uuid        NOT NULL,
    PRIMARY KEY (org_id, domain_id, local_part),
    UNIQUE (domain_id, local_part),
    FOREIGN KEY (org_id, domain_id) REFERENCES mail_domains (org_id, id),
    FOREIGN KEY (org_id, mailbox_id) REFERENCES objects (org_id, id)
);

CREATE INDEX mail_addresses_mailbox ON mail_addresses (org_id, mailbox_id);

ALTER TABLE mail_domains ENABLE ROW LEVEL SECURITY;
ALTER TABLE mail_domains FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON mail_domains USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE dkim_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE dkim_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON dkim_keys USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE mail_addresses ENABLE ROW LEVEL SECURITY;
ALTER TABLE mail_addresses FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON mail_addresses USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
