-- Chat's access rules (spec 4.10, 4.14, 8.2, decision 0052).

-- A container whose inheritance is capped at Commenter, as an announcement channel is: what it
-- inherits gives at most `view` and `comment`. Only an inheriting container is capped.
ALTER TABLE objects ADD COLUMN inherits_capped boolean NOT NULL DEFAULT false;
ALTER TABLE objects ADD CONSTRAINT objects_capped_inherits CHECK (inherits OR NOT inherits_capped);

-- An entry inherited through a capped container. It gives only the verbs its role shares with
-- Commenter, and holds no role.
ALTER TABLE access_entries ADD COLUMN capped boolean NOT NULL DEFAULT false;

-- The org's Direct container, which holds direct conversations. The store makes it the first
-- time it is asked for, journaled like any other new object, so orgs made before Chat get theirs
-- the same way as new ones.
ALTER TABLE orgs ADD COLUMN direct_id uuid UNIQUE;
ALTER TABLE orgs ADD FOREIGN KEY (id, direct_id) REFERENCES objects (org_id, id) DEFERRABLE INITIALLY DEFERRED;
