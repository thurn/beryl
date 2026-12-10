-- How many times each check ran, and failed, on each UTC day (`YYYY-MM-DD`) in each stage:
-- `gate`, `tipbefore`, `tipafter`, `agent`, `other`, or `unknown` for a result from a daemon
-- that did not say. `cpu_s` is the CPU seconds of those runs. `results` cannot answer this: it
-- keeps one row per input hash and is pruned within a week. Rows older than 35 days are
-- deleted (see `check_run_days::prune`).
CREATE TABLE check_run_days (
    day TEXT NOT NULL,
    check_name TEXT NOT NULL,
    stage TEXT NOT NULL,
    runs INTEGER NOT NULL,
    failures INTEGER NOT NULL,
    cpu_s REAL NOT NULL,
    PRIMARY KEY (day, check_name, stage)
) WITHOUT ROWID;
CREATE INDEX check_run_days_by_check ON check_run_days (check_name, day);
