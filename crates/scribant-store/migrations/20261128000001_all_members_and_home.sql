-- The All Members group and the org's home (spec 8.2, decision 0061).

-- Each org's All Members group: a group like any other in grants, whose members are every user
-- of the org, kept so by the store. Nobody adds to it or removes from it. The store makes it
-- the first time it is needed, under the org's write lock, so orgs made before it get theirs
-- the same way as new ones.
ALTER TABLE principals ADD COLUMN everyone boolean NOT NULL DEFAULT false;
ALTER TABLE principals ADD CONSTRAINT principals_everyone_is_group CHECK (NOT everyone OR kind = 'group');
CREATE UNIQUE INDEX principals_everyone ON principals (org_id) WHERE everyone;

-- Memberships the platform keeps, in All Members, were added by nobody.
ALTER TABLE group_members ALTER COLUMN added_by DROP NOT NULL;

-- The org's home: an open space named for the org, and its #home channel, which every member is
-- in. The server chooses their ids first and keeps them here, then makes whichever of the two
-- does not exist yet, at start, so that a start cut short finishes the same home the next time.
-- No foreign key, then: the ids are kept before their objects are made. The store never lets
-- the home be trashed, so they are never purged.
ALTER TABLE orgs ADD COLUMN home_space uuid UNIQUE;
ALTER TABLE orgs ADD COLUMN home_channel uuid UNIQUE;
ALTER TABLE orgs ADD CONSTRAINT orgs_home_together CHECK ((home_space IS NULL) = (home_channel IS NULL));
