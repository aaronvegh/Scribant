-- External contacts (spec 4.8, 8.3): outside addresses, known so that mail can name them. A
-- contact is a principal, so that a mail item's addressing fields can hold it as they hold
-- people and groups, but it holds no grant, belongs to no group and holds no org role: it only
-- receives the mail it is addressed in. The database itself keeps that so.

-- A contact's name is its display name, or its address when it has none, which may be longer
-- than a person's or a group's name.
ALTER TABLE principals DROP CONSTRAINT principals_kind_check;
ALTER TABLE principals ADD CONSTRAINT principals_kind_check CHECK (kind IN ('user', 'group', 'contact'));
ALTER TABLE principals DROP CONSTRAINT principals_name_check;
ALTER TABLE principals ADD CONSTRAINT principals_name_check
    CHECK (name <> '' AND length(name) <= CASE WHEN kind = 'contact' THEN 254 ELSE 200 END);

-- One row per contact, by its address: trimmed and in lower case (coldline_model::EmailAddress),
-- so one address is one contact.
CREATE TABLE external_contacts (
    org_id     uuid        NOT NULL,
    id         uuid        PRIMARY KEY,
    kind       text        NOT NULL DEFAULT 'contact' CHECK (kind = 'contact'),
    address    text        NOT NULL CHECK (address <> '' AND length(address) <= 254 AND address = lower(btrim(address))),
    created_at timestamptz NOT NULL,
    UNIQUE (org_id, id),
    UNIQUE (org_id, address),
    FOREIGN KEY (org_id, id, kind) REFERENCES principals (org_id, id, kind)
);

-- Who has found a contact by its address, and so may read it by its id: so that a draft naming
-- it shows its address to the draft's writer. Anyone who knows an address may find its contact;
-- an id alone reveals nothing.
CREATE TABLE contacts_found (
    org_id     uuid        NOT NULL,
    contact_id uuid        NOT NULL,
    user_kind  text        NOT NULL DEFAULT 'user' CHECK (user_kind = 'user'),
    user_id    uuid        NOT NULL,
    found_at   timestamptz NOT NULL,
    PRIMARY KEY (contact_id, user_id),
    FOREIGN KEY (org_id, contact_id) REFERENCES external_contacts (org_id, id),
    FOREIGN KEY (org_id, user_id, user_kind) REFERENCES principals (org_id, id, kind)
);

-- A contact in a granting field, such as a mail item's To, Cc or Bcc (spec 4.12, decision
-- 0030). It is kept here instead of in `grants`, with the same place in its field and the same
-- hiddenness, so the field reads back whole and a Bcc stays hidden; but it grants nothing.
CREATE TABLE field_contacts (
    org_id     uuid    NOT NULL,
    object_id  uuid    NOT NULL,
    field      text    NOT NULL CHECK (length(field) BETWEEN 1 AND 64),
    contact_id uuid    NOT NULL,
    hidden     boolean NOT NULL,
    position   integer NOT NULL CHECK (position >= 0),
    PRIMARY KEY (object_id, field, contact_id),
    FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id),
    FOREIGN KEY (org_id, contact_id) REFERENCES external_contacts (org_id, id)
);

CREATE INDEX field_contacts_contact ON field_contacts (org_id, contact_id);

-- A contact holds no grant and is in no group. Org roles need a user already (their foreign
-- key names `users`), so they need no trigger of their own. The trigger's argument names the
-- column that holds the principal.
CREATE FUNCTION coldline_refuse_contact() RETURNS trigger
    LANGUAGE plpgsql AS $$
DECLARE
    named uuid := (to_jsonb(NEW) ->> TG_ARGV[0])::uuid;
BEGIN
    IF EXISTS (SELECT 1 FROM principals WHERE id = named AND kind = 'contact') THEN
        RAISE EXCEPTION 'external contact % cannot be in %', named, TG_TABLE_NAME
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER grants_no_contact BEFORE INSERT OR UPDATE OF principal_id ON grants
    FOR EACH ROW EXECUTE FUNCTION coldline_refuse_contact('principal_id');
CREATE TRIGGER group_members_no_contact BEFORE INSERT OR UPDATE OF member_id ON group_members
    FOR EACH ROW EXECUTE FUNCTION coldline_refuse_contact('member_id');

-- Org isolation (spec 6.5).
ALTER TABLE external_contacts ENABLE ROW LEVEL SECURITY;
ALTER TABLE external_contacts FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON external_contacts USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE contacts_found ENABLE ROW LEVEL SECURITY;
ALTER TABLE contacts_found FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON contacts_found USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE field_contacts ENABLE ROW LEVEL SECURITY;
ALTER TABLE field_contacts FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON field_contacts USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
