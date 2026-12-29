-- Phase 0 step 3: principals, groups, org roles, roles, grants and access boundaries
-- (spec 4.8 to 4.14, 6.3; decision 0008).

-- Who may create spaces (spec 10.2). Other policies arrive with the admin console.
ALTER TABLE orgs ADD COLUMN space_creation text NOT NULL DEFAULT 'members'
    CHECK (space_creation IN ('members', 'admins'));

-- Anything that can hold a grant (spec 4.8). Plugins join when the plugin runtime does.
CREATE TABLE principals (
    id         uuid        PRIMARY KEY,
    org_id     uuid        NOT NULL REFERENCES orgs (id),
    kind       text        NOT NULL CHECK (kind IN ('user', 'group')),
    name       text        NOT NULL CHECK (name <> '' AND length(name) <= 200),
    created_at timestamptz NOT NULL,
    -- NULL only for an org's first Owner, who is created with the org.
    created_by uuid,
    UNIQUE (org_id, id),
    UNIQUE (org_id, id, kind)
);

-- Group names are unique within an org; people's names need not be.
CREATE UNIQUE INDEX principals_group_name ON principals (org_id, lower(name)) WHERE kind = 'group';

CREATE TABLE users (
    org_id uuid    NOT NULL,
    id     uuid    PRIMARY KEY,
    kind   text    NOT NULL DEFAULT 'user' CHECK (kind = 'user'),
    -- Disabled users can do nothing; their content stays (spec 10.3).
    active boolean NOT NULL DEFAULT true,
    FOREIGN KEY (org_id, id, kind) REFERENCES principals (org_id, id, kind)
);

CREATE TABLE group_members (
    org_id    uuid        NOT NULL,
    group_id  uuid        NOT NULL,
    group_kind text       NOT NULL DEFAULT 'group' CHECK (group_kind = 'group'),
    member_id uuid        NOT NULL,
    added_at  timestamptz NOT NULL,
    added_by  uuid        NOT NULL,
    PRIMARY KEY (group_id, member_id),
    FOREIGN KEY (org_id, group_id, group_kind) REFERENCES principals (org_id, id, kind),
    FOREIGN KEY (org_id, member_id) REFERENCES principals (org_id, id),
    CHECK (group_id <> member_id)
);

CREATE INDEX group_members_member ON group_members (member_id);

-- Every (principal, group) pair, direct or through nested groups, so that a principal set is
-- one lookup (spec 6.3). Rebuilt in the same transaction as every membership change.
CREATE TABLE principal_closure (
    org_id       uuid NOT NULL,
    principal_id uuid NOT NULL,
    group_id     uuid NOT NULL,
    PRIMARY KEY (principal_id, group_id),
    FOREIGN KEY (org_id, principal_id) REFERENCES principals (org_id, id),
    FOREIGN KEY (org_id, group_id) REFERENCES principals (org_id, id)
);

-- Org roles (spec 4.11). Every active user is a Member; these are held on top.
CREATE TABLE org_role_assignments (
    org_id      uuid        NOT NULL,
    user_id     uuid        NOT NULL REFERENCES users (id),
    role        text        NOT NULL CHECK (role IN ('owner', 'admin', 'auditor')),
    assigned_at timestamptz NOT NULL,
    -- NULL only for an org's first Owner.
    assigned_by uuid,
    PRIMARY KEY (user_id, role),
    FOREIGN KEY (org_id, user_id) REFERENCES principals (org_id, id)
);

-- Roles beyond the built-in six (spec 4.9): from plugin manifests, or defined by the org.
CREATE TABLE roles (
    org_id     uuid        NOT NULL REFERENCES orgs (id),
    name       text        NOT NULL,
    source     text        NOT NULL CHECK (source IN ('plugin', 'org')),
    -- The plugin's namespace, for plugin roles.
    owner      text,
    verbs      text[]      NOT NULL CHECK (cardinality(verbs) >= 1),
    -- NULL when the role applies to every type.
    types      text[],
    created_at timestamptz NOT NULL,
    created_by uuid        NOT NULL,
    -- Definition order, so the catalog is rebuilt exactly as it was built.
    seq        bigint      GENERATED ALWAYS AS IDENTITY,
    PRIMARY KEY (org_id, name),
    CHECK ((source = 'plugin') = (owner IS NOT NULL))
);

-- Grants: one principal, one role, one object (spec 4.10).
CREATE TABLE grants (
    id           uuid        PRIMARY KEY,
    org_id       uuid        NOT NULL,
    object_id    uuid        NOT NULL,
    principal_id uuid        NOT NULL,
    role         text        NOT NULL,
    granted_by   uuid        NOT NULL,
    granted_at   timestamptz NOT NULL,
    -- Checked at use: a lapsed grant counts for nothing (decision 0008).
    expires_at   timestamptz,
    reason       text        CHECK (length(reason) <= 1000),
    UNIQUE (org_id, id),
    UNIQUE (object_id, principal_id, role),
    FOREIGN KEY (org_id, object_id) REFERENCES objects (org_id, id),
    FOREIGN KEY (org_id, principal_id) REFERENCES principals (org_id, id)
);

CREATE INDEX grants_principal ON grants (org_id, principal_id);

-- Access boundaries (spec 4.14). A boundary is the org root, a container with inherits = false,
-- or an object with grants of its own. Every object points at its nearest boundary, at or above
-- itself. Columns are added, filled, then made NOT NULL (spec 6.10, expand and contract).
ALTER TABLE objects ADD COLUMN is_boundary boolean;
ALTER TABLE objects ADD COLUMN acl_root uuid;

UPDATE objects SET is_boundary = (parent_id IS NULL OR NOT inherits);
UPDATE objects o SET acl_root = (
    SELECT a.id
    FROM unnest(o.path || o.id) WITH ORDINALITY AS a (id, ord)
    JOIN objects b ON b.id = a.id
    WHERE b.is_boundary
    ORDER BY a.ord DESC
    LIMIT 1
);

ALTER TABLE objects ALTER COLUMN is_boundary SET NOT NULL;
ALTER TABLE objects ALTER COLUMN acl_root SET NOT NULL;
ALTER TABLE objects ADD FOREIGN KEY (org_id, acl_root) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE objects ADD CHECK (NOT is_boundary OR acl_root = id);
ALTER TABLE objects ADD CHECK (is_boundary OR (parent_id IS NOT NULL AND inherits));
CREATE INDEX objects_acl_root ON objects (acl_root);

-- Each boundary's full effective grant list: its own grants plus everything inherited, one row
-- per grant (spec 4.14). Rewritten in the same transaction as any grant change, move or
-- inheritance switch.
CREATE TABLE access_entries (
    org_id       uuid NOT NULL,
    boundary_id  uuid NOT NULL,
    grant_id     uuid NOT NULL,
    principal_id uuid NOT NULL,
    role         text NOT NULL,
    expires_at   timestamptz,
    PRIMARY KEY (boundary_id, grant_id),
    FOREIGN KEY (org_id, boundary_id) REFERENCES objects (org_id, id),
    FOREIGN KEY (org_id, grant_id) REFERENCES grants (org_id, id) ON DELETE CASCADE
);

CREATE INDEX access_entries_principal ON access_entries (boundary_id, principal_id);

-- Org isolation (spec 6.5).
ALTER TABLE principals ENABLE ROW LEVEL SECURITY;
ALTER TABLE principals FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON principals USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE users ENABLE ROW LEVEL SECURITY;
ALTER TABLE users FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON users USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE group_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE group_members FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON group_members USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE principal_closure ENABLE ROW LEVEL SECURITY;
ALTER TABLE principal_closure FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON principal_closure USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE org_role_assignments ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_role_assignments FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON org_role_assignments USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE roles FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON roles USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE grants FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON grants USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

ALTER TABLE access_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE access_entries FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON access_entries USING (org_id = coldline_current_org()) WITH CHECK (org_id = coldline_current_org());

-- History records ownership transfers and inheritance switches too.
ALTER TABLE object_versions DROP CONSTRAINT object_versions_change_check;
ALTER TABLE object_versions ADD CONSTRAINT object_versions_change_check
    CHECK (change IN ('create', 'update', 'move', 'trash', 'restore', 'transition', 'owner', 'inherits'));
