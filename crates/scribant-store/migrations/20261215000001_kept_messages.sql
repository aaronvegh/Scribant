-- What a windowed snapshot keeps however old, besides notifications (decision 0054): the
-- messages a user saved or set a reminder on, and pinned messages, which have no holder.
CREATE INDEX annotations_kept ON annotations (org_id, holder, object_id)
    WHERE kind IN ('coldline.chat.saved', 'coldline.chat.reminder', 'coldline.chat.pin');
