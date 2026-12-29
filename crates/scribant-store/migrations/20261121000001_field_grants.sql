-- Implicit grants from fields (spec 4.12, decision 0030).
--
-- A field that grants a role, such as a conversation's participants or a mail item's
-- recipients, gives each principal in it a row here beside the explicit grants, written from
-- the field in the same transaction as the body. Boundaries, inheritance and listing then treat
-- them exactly as grants. `field` names the source; an explicit grant has none. A hidden
-- field's principals (Bcc) are kept only here, in order, and never in the body.

ALTER TABLE grants ADD COLUMN field text CHECK (length(field) BETWEEN 1 AND 64);
ALTER TABLE grants ADD COLUMN hidden boolean NOT NULL DEFAULT false;
ALTER TABLE grants ADD COLUMN position integer CHECK (position >= 0);

-- A field's grants have a place in it, and lapse only when the field changes; only they can
-- be hidden.
ALTER TABLE grants ADD CHECK (
    (field IS NULL AND position IS NULL AND NOT hidden)
    OR (field IS NOT NULL AND position IS NOT NULL AND expires_at IS NULL AND reason IS NULL)
);

-- One explicit grant per (object, principal, role); one row per principal in each field.
ALTER TABLE grants DROP CONSTRAINT grants_org_id_object_id_principal_id_role_key;
CREATE UNIQUE INDEX grants_explicit ON grants (org_id, object_id, principal_id, role) WHERE field IS NULL;
CREATE UNIQUE INDEX grants_from_fields ON grants (org_id, object_id, field, principal_id) WHERE field IS NOT NULL;
