-- The org's policies that the admin console sets (spec 10.2). Each has a safe default.
ALTER TABLE orgs
    -- A new device waits for an Owner or Admin to approve it. Off, an invitation is enough.
    ADD COLUMN device_approval boolean NOT NULL DEFAULT false,
    -- Whether a device may keep its key in software, as the command line does.
    ADD COLUMN software_keys boolean NOT NULL DEFAULT true,
    -- The most devices one person may have enrolled. None is no limit.
    ADD COLUMN max_devices integer CHECK (max_devices IS NULL OR max_devices BETWEEN 1 AND 100),
    -- Who may send mail to addresses outside the org, of those a mailbox lets send at all.
    ADD COLUMN external_mail text NOT NULL DEFAULT 'members'
        CHECK (external_mail IN ('members', 'admins', 'nobody')),
    -- Whether a sender is told when mail inside the org was read.
    ADD COLUMN mail_receipts boolean NOT NULL DEFAULT true,
    -- Whether emergency access waits for a second Owner or Admin (spec 4.11).
    ADD COLUMN emergency_approval boolean NOT NULL DEFAULT false;

-- Who last changed each policy, and when: the console shows it beside the policy. The audit log
-- has every change; the server's role cannot read that.
CREATE TABLE policy_changes (
    org_id     uuid        NOT NULL REFERENCES orgs (id),
    policy     text        NOT NULL,
    changed_by uuid        NOT NULL,
    changed_at timestamptz NOT NULL,
    PRIMARY KEY (org_id, policy),
    FOREIGN KEY (org_id, changed_by) REFERENCES principals (org_id, id)
);
ALTER TABLE policy_changes ENABLE ROW LEVEL SECURITY;
ALTER TABLE policy_changes FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON policy_changes USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());
