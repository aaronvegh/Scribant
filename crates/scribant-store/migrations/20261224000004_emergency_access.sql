-- Emergency access (spec 4.11): an Owner or Admin asks to see one object or container, with
-- a reason, and holds Viewer on it for a set time. A row is a request and what became of
-- it: it waits where the org asks for a second Owner or Admin, is granted, refused, taken
-- back, or ended early. A granted one is over when its time is up.
CREATE TABLE emergency_requests (
    org_id       uuid        NOT NULL REFERENCES orgs (id),
    id           uuid        NOT NULL,
    object_id    uuid        NOT NULL,
    requester    uuid        NOT NULL,
    reason       text        NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    hours        integer     NOT NULL CHECK (hours BETWEEN 1 AND 168),
    state        text        NOT NULL CHECK (state IN ('waiting', 'granted', 'refused', 'withdrawn', 'ended')),
    requested_at timestamptz NOT NULL,
    -- Who approved or refused it, or ended it early.
    decided_by   uuid,
    decided_at   timestamptz,
    -- The Viewer grant it gave, and when that lapses.
    grant_id     uuid,
    expires_at   timestamptz,
    PRIMARY KEY (org_id, id),
    FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id),
    FOREIGN KEY (org_id, requester) REFERENCES principals (org_id, id),
    CHECK ((state IN ('granted', 'ended')) = (expires_at IS NOT NULL))
);
ALTER TABLE emergency_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE emergency_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON emergency_requests USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- What someone does under a grant of theirs is tagged with its request: found by who they are.
CREATE INDEX emergency_requests_open ON emergency_requests (org_id, requester) WHERE state = 'granted';
CREATE INDEX emergency_requests_newest ON emergency_requests (org_id, requested_at DESC);
