-- The console's Getting Started (spec 10.1) is shown to those who run the org until one of
-- them hides it. Kept with the org's policies, as it is changed and recorded the same way.
ALTER TABLE orgs ADD COLUMN started_hidden boolean NOT NULL DEFAULT false;
