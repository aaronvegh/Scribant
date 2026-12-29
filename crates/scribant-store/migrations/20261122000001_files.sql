-- Phase 1 step 6: the file service for attachments (spec 4.5, 5.9, 6.5, decision 0031).
--
-- File content lives in object storage, sealed with a data key per blob. This database holds
-- each data key wrapped by its org's file key, which is itself sealed by the instance's master
-- key; neither key is ever stored in the clear. A blob is named in storage by a random id, so
-- storage reveals nothing of the content; its hash is kept here, for deduplication within one
-- org (spec 5.9).

-- Each org's file keys, sealed by the master key. Rotation adds a version and rewraps every
-- data key under it; blobs are left as they are (spec 6.5).
CREATE TABLE org_file_keys (
    org_id     uuid        NOT NULL REFERENCES orgs (id),
    version    integer     NOT NULL CHECK (version >= 1),
    sealed     bytea       NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (org_id, version)
);

-- The most a file may hold in each org: 5 GiB unless the org says otherwise (spec 5.9).
ALTER TABLE orgs ADD COLUMN max_file_bytes bigint NOT NULL DEFAULT 5368709120 CHECK (max_file_bytes > 0);

-- Stored content, deduplicated within an org by its SHA-256.
CREATE TABLE blobs (
    org_id      uuid        NOT NULL REFERENCES orgs (id),
    id          uuid        NOT NULL,
    sha256      bytea       NOT NULL CHECK (length(sha256) = 32),
    size        bigint      NOT NULL CHECK (size >= 0),
    data_key    bytea       NOT NULL,
    key_version integer     NOT NULL,
    created_at  timestamptz NOT NULL,
    PRIMARY KEY (org_id, id),
    UNIQUE (org_id, sha256),
    FOREIGN KEY (org_id, key_version) REFERENCES org_file_keys (org_id, version)
);

-- Uploads in progress. The ticket is a bearer secret for sending parts over HTTP; only its
-- hash is kept. An upload makes a new file in `parent_id`, or a new version of `file_id`.
CREATE TABLE uploads (
    org_id      uuid        NOT NULL REFERENCES orgs (id),
    id          uuid        NOT NULL,
    ticket_hash bytea       NOT NULL UNIQUE CHECK (length(ticket_hash) = 32),
    created_by  uuid        NOT NULL,
    device_id   uuid        NOT NULL,
    parent_id   uuid,
    file_id     uuid,
    name        text        NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    media_type  text        NOT NULL CHECK (length(media_type) BETWEEN 3 AND 255),
    size        bigint      NOT NULL CHECK (size >= 0),
    sha256      bytea       NOT NULL CHECK (length(sha256) = 32),
    data_key    bytea       NOT NULL,
    key_version integer     NOT NULL,
    created_at  timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    PRIMARY KEY (org_id, id),
    CHECK ((parent_id IS NULL) <> (file_id IS NULL)),
    FOREIGN KEY (org_id, key_version) REFERENCES org_file_keys (org_id, version),
    FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id)
);

-- The parts of an upload that have arrived.
CREATE TABLE upload_parts (
    org_id    uuid        NOT NULL,
    upload_id uuid        NOT NULL,
    part      integer     NOT NULL CHECK (part >= 0),
    stored_at timestamptz NOT NULL,
    PRIMARY KEY (org_id, upload_id, part),
    FOREIGN KEY (org_id, upload_id) REFERENCES uploads (org_id, id) ON DELETE CASCADE
);

-- Every version of every file, each pointing at its blob, and its thumbnail once made.
CREATE TABLE file_versions (
    org_id          uuid        NOT NULL,
    file_id         uuid        NOT NULL,
    version         integer     NOT NULL CHECK (version >= 1),
    blob_id         uuid        NOT NULL,
    name            text        NOT NULL,
    media_type      text        NOT NULL,
    created_by      uuid        NOT NULL,
    created_at      timestamptz NOT NULL,
    thumbnail_id    uuid,
    thumbnail_type  text        CHECK (thumbnail_type IN ('image/png', 'image/jpeg')),
    width           integer     CHECK (width >= 1),
    height          integer     CHECK (height >= 1),
    PRIMARY KEY (org_id, file_id, version),
    FOREIGN KEY (org_id, file_id) REFERENCES objects (org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, blob_id) REFERENCES blobs (org_id, id),
    FOREIGN KEY (org_id, thumbnail_id) REFERENCES blobs (org_id, id),
    CHECK ((thumbnail_id IS NULL) = (thumbnail_type IS NULL))
);

CREATE INDEX file_versions_blob ON file_versions (org_id, blob_id);

-- Download tickets: bearer secrets for one file version, kept as hashes, valid for five minutes
-- and only while the session that asked for them lasts (spec 5.9).
CREATE TABLE download_tickets (
    org_id      uuid        NOT NULL REFERENCES orgs (id),
    ticket_hash bytea       NOT NULL CHECK (length(ticket_hash) = 32),
    file_id     uuid        NOT NULL,
    version     integer     NOT NULL,
    thumbnail   boolean     NOT NULL,
    user_id     uuid        NOT NULL,
    device_id   uuid        NOT NULL,
    session_id  uuid        NOT NULL,
    expires_at  timestamptz NOT NULL,
    PRIMARY KEY (org_id, ticket_hash),
    FOREIGN KEY (org_id, file_id, version) REFERENCES file_versions (org_id, file_id, version) ON DELETE CASCADE,
    FOREIGN KEY (org_id, device_id) REFERENCES devices (org_id, id)
);

CREATE INDEX download_tickets_session ON download_tickets (org_id, session_id);

ALTER TABLE org_file_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_file_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON org_file_keys USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE blobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE blobs FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON blobs USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE uploads ENABLE ROW LEVEL SECURITY;
ALTER TABLE uploads FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON uploads USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE upload_parts ENABLE ROW LEVEL SECURITY;
ALTER TABLE upload_parts FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON upload_parts USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE file_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON file_versions USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE download_tickets ENABLE ROW LEVEL SECURITY;
ALTER TABLE download_tickets FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON download_tickets USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- Attachments (spec 4.5): an `attachment` link made by someone with `share` on its target gives
-- everyone who can view the source Viewer on the target. These grants name the link's source
-- in `via`, are rewritten whenever the source's access changes, and go with the link.
ALTER TABLE grants ADD COLUMN via uuid;
ALTER TABLE grants DROP CONSTRAINT grants_check;
ALTER TABLE grants ADD CONSTRAINT grants_source CHECK (
    (field IS NULL AND via IS NULL AND position IS NULL AND NOT hidden)
    OR (field IS NOT NULL AND via IS NULL AND position IS NOT NULL AND expires_at IS NULL AND reason IS NULL)
    OR (via IS NOT NULL AND field IS NULL AND position IS NULL AND reason IS NULL)
);
DROP INDEX grants_explicit;
CREATE UNIQUE INDEX grants_explicit ON grants (org_id, object_id, principal_id, role) WHERE field IS NULL AND via IS NULL;
CREATE UNIQUE INDEX grants_via_links ON grants (org_id, object_id, via, principal_id) WHERE via IS NOT NULL;
CREATE INDEX links_attachments ON links (org_id, source_id) WHERE link_type = 'attachment';
ALTER TABLE grants ADD FOREIGN KEY (org_id, via) REFERENCES objects (org_id, id) ON DELETE CASCADE;
