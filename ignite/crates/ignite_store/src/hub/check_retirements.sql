-- Verified tips record open regression checks confirmed absent by an authoritative listing,
-- and explicit check retirements are audited in `check_retirements` separately from passing.
ALTER TABLE tips ADD COLUMN regression_absences TEXT;

CREATE TABLE check_retirements (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  check_name TEXT NOT NULL,
  ticket TEXT NOT NULL,
  commit_sha TEXT NOT NULL,
  actor TEXT NOT NULL,
  machine TEXT NOT NULL,
  note TEXT NOT NULL,
  evidence TEXT NOT NULL,
  at TEXT NOT NULL
);
CREATE INDEX check_retirements_check ON check_retirements(check_name, at);
