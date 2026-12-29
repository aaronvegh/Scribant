-- A container's newest children, for sync windows and for paging back through them (spec 5.6,
-- decision 0054). Ids are UUIDv7s, so their order is the order they were made in.
CREATE INDEX objects_parent_id ON objects (org_id, parent_id, id);

-- A user's notifications, which a windowed snapshot keeps however old (decision 0054).
CREATE INDEX annotations_notified ON annotations (org_id, holder, object_id)
    WHERE kind = 'coldline.notification';
