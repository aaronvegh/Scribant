-- The text of a file's version, to search by (spec 6.4, decision 0114): read by the server from
-- plain text, and by the preview converter from PDFs and Office files, by the job that makes the
-- version's preview. NULL until it has been read; empty for a file with none. At most 1 MiB.
ALTER TABLE file_versions
    ADD COLUMN text text CHECK (octet_length(text) <= 1048576);

-- Files stored before there was text are read now: each file's current version of a kind that
-- has text gets the job again, which reads the text and leaves a thumbnail already made as it
-- is. Row-level security would hide every org from this migration, so it is lifted for the
-- copy only, as in the notifications migration.
SELECT set_config('coldline.jobs', 'worker', true);
ALTER TABLE file_versions NO FORCE ROW LEVEL SECURITY;
ALTER TABLE objects NO FORCE ROW LEVEL SECURITY;
ALTER TABLE blobs NO FORCE ROW LEVEL SECURITY;
INSERT INTO jobs (id, org_id, kind, key, payload, run_at)
SELECT uuidv7(), v.org_id, 'thumbnail', v.file_id::text || '/' || v.version::text,
       jsonb_build_object('file', v.file_id, 'version', v.version), now()
FROM file_versions v
JOIN objects o ON o.org_id = v.org_id AND o.id = v.file_id
JOIN blobs b ON b.org_id = v.org_id AND b.id = v.blob_id
WHERE (o.body->>'file_version')::integer = v.version
  AND o.state <> 'purged'
  AND (lower(trim(split_part(v.media_type, ';', 1))) IN (
          'text/plain', 'text/markdown', 'text/x-markdown', 'text/csv', 'text/tab-separated-values')
       OR (b.size <= 134217728 AND lower(trim(split_part(v.media_type, ';', 1))) IN (
          'application/pdf', 'application/msword',
          'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
          'application/vnd.ms-excel',
          'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
          'application/vnd.ms-powerpoint',
          'application/vnd.openxmlformats-officedocument.presentationml.presentation',
          'application/vnd.oasis.opendocument.text', 'application/vnd.oasis.opendocument.spreadsheet',
          'application/vnd.oasis.opendocument.presentation', 'application/rtf', 'text/rtf')))
ON CONFLICT DO NOTHING;
ALTER TABLE blobs FORCE ROW LEVEL SECURITY;
ALTER TABLE objects FORCE ROW LEVEL SECURITY;
ALTER TABLE file_versions FORCE ROW LEVEL SECURITY;
SELECT set_config('coldline.jobs', '', true);
