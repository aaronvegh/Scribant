-- For a change that altered only the grants some principals hold on its object, those
-- principals. Everyone else can view what they could before, so the hub need not work out
-- their access again (decision 0168). NULL when the change may alter anyone's access.
ALTER TABLE events ADD COLUMN grantees uuid[];
ALTER TABLE events ADD CONSTRAINT events_grantees CHECK (grantees IS NULL OR access = 'subtree');
