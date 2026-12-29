-- Phase 2 step 11: collaborative documents (spec 4.6, 5.8, decision 0107).
--
-- A document's content is Yjs state, kept beside its object: a snapshot, and the updates
-- editors have sent since, numbered in order. A job merges the updates into a new snapshot and
-- removes them. Both go with the object when it is purged.
CREATE TABLE documents (
    org_id        uuid   NOT NULL,
    id            uuid   NOT NULL,
    -- The merge of every update up to and including `snapshot_upto`, as one Yjs v1 update.
    snapshot      bytea  NOT NULL,
    snapshot_upto bigint NOT NULL DEFAULT 0 CHECK (snapshot_upto >= 0),
    -- The number the next update takes.
    next_update   bigint NOT NULL DEFAULT 1 CHECK (next_update > snapshot_upto),
    PRIMARY KEY (org_id, id),
    FOREIGN KEY (org_id, id) REFERENCES objects (org_id, id) ON DELETE CASCADE
);

-- Updates since the snapshot. `session` is the document session that sent it, so that it is
-- not sent back there.
CREATE TABLE document_updates (
    org_id      uuid        NOT NULL,
    document_id uuid        NOT NULL,
    n           bigint      NOT NULL CHECK (n >= 1),
    bytes       bytea       NOT NULL CHECK (length(bytes) <= 8388608),
    session     uuid        NOT NULL,
    by_user     uuid        NOT NULL,
    at          timestamptz NOT NULL,
    PRIMARY KEY (org_id, document_id, n),
    FOREIGN KEY (org_id, document_id) REFERENCES documents (org_id, id) ON DELETE CASCADE
);

ALTER TABLE documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE documents FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON documents USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE document_updates ENABLE ROW LEVEL SECURITY;
ALTER TABLE document_updates FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON document_updates USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
