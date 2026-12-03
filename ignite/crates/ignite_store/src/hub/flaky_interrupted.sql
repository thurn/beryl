-- Whether a flaky record's failed try was ended by a signal or a cancellation rather than by the
-- check failing (such a record counts toward nothing), and how many checks failed on the first
-- try of its command (when many did, the machine or the build is at fault, not the checks).
ALTER TABLE flaky ADD COLUMN interrupted INTEGER NOT NULL DEFAULT 0;
ALTER TABLE flaky ADD COLUMN failed_in_command INTEGER NOT NULL DEFAULT 0;
