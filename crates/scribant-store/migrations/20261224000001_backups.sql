-- The instance's own backups (spec 6.9, decision 0190): when they are taken, where they go and
-- for how long they are kept, as Owners and Admins set them in the console, and what the
-- backup service did about it. The service runs beside the server, since the server never
-- holds the administrator's password that a backup needs.
--
-- Neither table is any org's, so both are read and written as the job worker is: the server
-- after it has checked who asks, and the backup service.

-- One row, made when backups are first set or the service first runs.
CREATE TABLE backup_settings (
    one              boolean     PRIMARY KEY DEFAULT true CHECK (one),
    -- A backup every this many hours, counted from `at_hour`; 0 is no schedule.
    every_hours      integer     NOT NULL DEFAULT 0 CHECK (every_hours IN (0, 1, 2, 3, 4, 6, 8, 12, 24)),
    -- The hour of the day, in `time_zone`, that the schedule counts from.
    at_hour          integer     NOT NULL DEFAULT 3 CHECK (at_hour BETWEEN 0 AND 23),
    time_zone        text        NOT NULL DEFAULT 'UTC',
    -- A backup older than this many days is removed, but never the newest good one.
    keep_days        integer     NOT NULL DEFAULT 14 CHECK (keep_days BETWEEN 1 AND 3650),
    -- 'folder' is the install's own backups folder; 's3' is the bucket below.
    place            text        NOT NULL DEFAULT 'folder' CHECK (place IN ('folder', 's3')),
    s3_bucket        text,
    s3_region        text,
    s3_endpoint      text,
    s3_access_key_id text,
    -- The bucket's secret access key, sealed with the master key. It is never sent to an app.
    s3_secret        bytea,
    CHECK (place <> 's3' OR (s3_bucket IS NOT NULL AND s3_region IS NOT NULL
        AND s3_access_key_id IS NOT NULL AND s3_secret IS NOT NULL)),
    changed_at       timestamptz,
    -- "Back up now": when it was asked, until the service begins that backup.
    asked_at         timestamptz,
    -- When the backup service last looked, and the backup it is taking, if it is.
    worker_seen_at   timestamptz,
    running_since    timestamptz,
    -- What the place held when the service last listed it: complete backups and their bytes.
    kept_count       integer,
    kept_bytes       bigint,
    listed_at        timestamptz,
    -- Why the place could not be listed or tidied, when it could not.
    place_error      text
);
ALTER TABLE backup_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE backup_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY worker ON backup_settings USING (coldline_job_worker()) WITH CHECK (coldline_job_worker());

-- Each backup the service finished, good or not. One it was stopped in the middle of leaves no
-- row: its time is still due, so it is taken again.
CREATE TABLE backup_runs (
    id          uuid        PRIMARY KEY,
    -- Asked for by a person, not the schedule.
    asked       boolean     NOT NULL,
    place       text        NOT NULL CHECK (place IN ('folder', 's3')),
    started_at  timestamptz NOT NULL,
    finished_at timestamptz NOT NULL,
    -- Made, checked, and found whole.
    good        boolean     NOT NULL,
    -- The backup's name, when one was made.
    name        text,
    -- Its database dump and file content, in bytes.
    bytes       bigint,
    -- Why it failed, when it did.
    error       text
);
CREATE INDEX backup_runs_started ON backup_runs (started_at DESC);
ALTER TABLE backup_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE backup_runs FORCE ROW LEVEL SECURITY;
CREATE POLICY worker ON backup_runs USING (coldline_job_worker()) WITH CHECK (coldline_job_worker());
