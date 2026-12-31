-- The address a mailbox sends from (spec 8.3): the one chosen for it, or else its oldest on a
-- verified domain.
ALTER TABLE mail_addresses ADD COLUMN sends boolean NOT NULL DEFAULT false;
CREATE UNIQUE INDEX mail_addresses_sends ON mail_addresses (org_id, mailbox_id) WHERE sends;

-- The address each item sent outside went out from. Its Message-ID is at that address's domain,
-- and an answer names it so, whichever address its mailbox sends from by then.
CREATE TABLE mail_sent_from (
    org_id  uuid NOT NULL,
    item_id uuid NOT NULL,
    address text NOT NULL,
    PRIMARY KEY (org_id, item_id),
    FOREIGN KEY (org_id, item_id) REFERENCES objects (org_id, id) ON DELETE CASCADE
);
ALTER TABLE mail_sent_from ENABLE ROW LEVEL SECURITY;
ALTER TABLE mail_sent_from FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON mail_sent_from USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- What was sent before went out from the oldest, as far as anyone can tell now. Row-level security
-- would hide the rows from this migration, so it is lifted for the change only.
ALTER TABLE mail_sent_from NO FORCE ROW LEVEL SECURITY;
ALTER TABLE objects NO FORCE ROW LEVEL SECURITY;
ALTER TABLE annotations NO FORCE ROW LEVEL SECURITY;
ALTER TABLE principals NO FORCE ROW LEVEL SECURITY;
ALTER TABLE mail_addresses NO FORCE ROW LEVEL SECURITY;
ALTER TABLE mail_domains NO FORCE ROW LEVEL SECURITY;
INSERT INTO mail_sent_from (org_id, item_id, address)
    SELECT DISTINCT ON (o.id) o.org_id, o.id, a.local_part || '@' || d.name
    FROM annotations n
    JOIN objects o ON o.org_id = n.org_id AND o.id = n.object_id AND o.state <> 'purged'
    JOIN principals p ON p.org_id = o.org_id
        AND p.id::text = CASE jsonb_typeof(o.body->'from') WHEN 'array' THEN o.body->'from'->>0 ELSE o.body->>'from' END
    JOIN mail_addresses a ON a.org_id = o.org_id AND a.mailbox_id = p.mailbox
    JOIN mail_domains d ON d.org_id = a.org_id AND d.id = a.domain_id AND d.verified_at IS NOT NULL
    WHERE n.kind = 'coldline.mail.outgoing' AND n.holder IS NULL
    ORDER BY o.id, a.created_at, a.local_part, d.name;
ALTER TABLE mail_sent_from FORCE ROW LEVEL SECURITY;
ALTER TABLE objects FORCE ROW LEVEL SECURITY;
ALTER TABLE annotations FORCE ROW LEVEL SECURITY;
ALTER TABLE principals FORCE ROW LEVEL SECURITY;
ALTER TABLE mail_addresses FORCE ROW LEVEL SECURITY;
ALTER TABLE mail_domains FORCE ROW LEVEL SECURITY;
