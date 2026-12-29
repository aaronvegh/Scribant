-- Mail going out (spec 6.8, decision 0099): each contact's run of hard bounces, cleared by a
-- delivery or by mail from the address. After three in a row the address is undeliverable for
-- thirty days, or until mail comes from it, and mail to it fails without being sent.
ALTER TABLE external_contacts
    ADD COLUMN hard_bounces        integer     NOT NULL DEFAULT 0 CHECK (hard_bounces >= 0),
    ADD COLUMN undeliverable_until timestamptz;
