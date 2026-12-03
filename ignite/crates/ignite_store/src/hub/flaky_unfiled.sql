-- Upkeep asks how many flaky records have no ticket yet, and when the newest was reported, on
-- every pass. `flaky` has no rowid, so without this index each of those questions scans the
-- whole table, including every saved output.
CREATE INDEX flaky_unfiled ON flaky (at) WHERE filed IS NULL;
