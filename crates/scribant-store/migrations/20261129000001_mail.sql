-- Mail's container and mailboxes (spec 8.3, decision 0065).

-- The org's Mail container, which holds mailboxes and mail items. The store makes it the first
-- time it is asked for, as it does the Direct container.
ALTER TABLE orgs ADD COLUMN mail_id uuid UNIQUE;
ALTER TABLE orgs ADD FOREIGN KEY (id, mail_id) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;

-- A mailbox's audience: a group the store keeps, holding the mailbox's user and their delegates,
-- or the group a role mailbox is linked to. Mail is addressed to it. Nobody changes its members
-- through the group commands.
ALTER TABLE principals ADD COLUMN mailbox uuid UNIQUE;
ALTER TABLE principals ADD CONSTRAINT principals_mailbox_is_group CHECK (mailbox IS NULL OR (kind = 'group' AND NOT everyone));
ALTER TABLE principals ADD FOREIGN KEY (org_id, mailbox) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;
