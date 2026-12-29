-- A code a person's device offers for their own new device (spec 5.3, 10.3, decision 0136): it
-- is an enrolment code like an admin's, issued by the person themselves, good once and for ten
-- minutes, and it names the device that offered it. Revoking that device withdraws it unused.
ALTER TABLE enrolment_codes ADD COLUMN offered_by uuid;
ALTER TABLE enrolment_codes
    ADD FOREIGN KEY (org_id, offered_by) REFERENCES devices (org_id, id);
-- A device offers a code only for its own user, who issued it.
ALTER TABLE enrolment_codes ADD CHECK (offered_by IS NULL OR issued_by = user_id);
CREATE INDEX enrolment_codes_offered_by ON enrolment_codes (org_id, offered_by)
    WHERE offered_by IS NOT NULL;
