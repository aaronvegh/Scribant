-- Upgrading the server from the console (spec 6.9, decision 0200). An Owner asks; the helper,
-- which runs beside the server and holds Docker's socket, does it and records how it goes. The
-- two meet here and nowhere else.
--
-- As with the instance's backups, these are no org's: the server reads and writes them after it
-- has checked who asks, and the helper as the job worker does.

-- One row, made when the helper first runs: when it last looked.
CREATE TABLE upgrade_helper (
    one     boolean     PRIMARY KEY DEFAULT true CHECK (one),
    seen_at timestamptz NOT NULL
);
ALTER TABLE upgrade_helper ENABLE ROW LEVEL SECURITY;
ALTER TABLE upgrade_helper FORCE ROW LEVEL SECURITY;
CREATE POLICY worker ON upgrade_helper USING (coldline_job_worker()) WITH CHECK (coldline_job_worker());

CREATE TABLE upgrades (
    id           uuid        PRIMARY KEY,
    -- Who asked, and in which org.
    org_id       uuid        NOT NULL,
    asked_by     uuid        NOT NULL,
    asked_at     timestamptz NOT NULL,
    from_version text        NOT NULL,
    version      text        NOT NULL,
    -- When the helper began, and what it is doing.
    started_at   timestamptz,
    step         text        CHECK (step IN ('backup', 'fetch', 'start', 'back')),
    -- The backup it took first.
    backup       text,
    backup_at    timestamptz,
    -- From when the server was away.
    away_from    timestamptz,
    finished_at  timestamptz,
    -- 'done'; 'stopped', before anything was changed; 'undone', the version before runs again;
    -- 'stuck', neither runs, until someone sees to it at the machine.
    outcome      text        CHECK (outcome IN ('done', 'stopped', 'undone', 'stuck')),
    error        text,
    CHECK ((finished_at IS NULL) = (outcome IS NULL))
);
-- One at a time.
CREATE UNIQUE INDEX upgrades_one ON upgrades ((true)) WHERE finished_at IS NULL;
CREATE INDEX upgrades_asked ON upgrades (asked_at DESC);
ALTER TABLE upgrades ENABLE ROW LEVEL SECURITY;
ALTER TABLE upgrades FORCE ROW LEVEL SECURITY;
CREATE POLICY worker ON upgrades USING (coldline_job_worker()) WITH CHECK (coldline_job_worker());

-- The oldest release that can use this database (spec 6.10). A release only adds to it, so the
-- one before can run on it again if the new one does not start. A migration that takes away
-- what a release used raises this to the release that stopped
-- using it.
CREATE TABLE schema_floor (
    one     boolean PRIMARY KEY DEFAULT true CHECK (one),
    release text    NOT NULL
);
INSERT INTO schema_floor (release) VALUES ('0.6.1');
