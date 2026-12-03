DROP TABLE IF EXISTS nominee_rejection_votes;
ALTER TABLE delegates DROP COLUMN IF EXISTS vote_generation;
ALTER TABLE delegate_ratings DROP COLUMN IF EXISTS cycle_id;
ALTER TABLE nominated_delegates DROP COLUMN IF EXISTS cycle_id;
