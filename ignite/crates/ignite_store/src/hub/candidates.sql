-- Release candidate verdicts (`ignite candidate <commit>`): one row per commit and platform,
-- replaced by a newer run there. `failing`, `skipped` and `missing` are JSON arrays of names.
-- `size_report` is the JSON size report a release build posted for the commit and platform,
-- NULL until one arrives. Upkeep deletes rows 90 days after their run finished.
CREATE TABLE candidates (
    commit_sha TEXT NOT NULL,
    platform TEXT NOT NULL,
    outcome TEXT NOT NULL,
    failing TEXT NOT NULL,
    skipped TEXT NOT NULL,
    missing TEXT NOT NULL,
    machine TEXT NOT NULL,
    started TEXT,
    finished TEXT NOT NULL,
    size_report TEXT,
    PRIMARY KEY (commit_sha, platform)
) WITHOUT ROWID;
CREATE INDEX candidates_by_finished ON candidates (finished);
