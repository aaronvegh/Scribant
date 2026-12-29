-- Previews made by the converter (spec 8.4, decision 0110). An Office file's version keeps a PDF
-- of itself for the viewer, beside its thumbnail; both are made by the same job and recorded
-- together. A download ticket says which of the three it serves: the content, the thumbnail or
-- the preview.

ALTER TABLE file_versions
    ADD COLUMN preview_id   uuid,
    ADD COLUMN preview_type text CHECK (preview_type = 'application/pdf'),
    ADD FOREIGN KEY (org_id, preview_id) REFERENCES blobs (org_id, id),
    ADD CHECK ((preview_id IS NULL) = (preview_type IS NULL)),
    ADD CHECK (preview_id IS NULL OR thumbnail_id IS NOT NULL);

ALTER TABLE download_tickets
    ADD COLUMN preview boolean NOT NULL DEFAULT false,
    ADD CHECK (NOT (thumbnail AND preview));
