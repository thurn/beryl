-- breaking: adds the harness outcome, which an older build cannot read back.
-- A fix to shared harness code is its own outcome, so it is neither a product catch nor evidence
-- against the check. SQLite cannot change a CHECK constraint, so the table is rebuilt.
CREATE TABLE check_fix_outcomes_new (
    close_seq INTEGER NOT NULL,
    check_name TEXT NOT NULL,
    ticket TEXT NOT NULL,
    at TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('product', 'test-only', 'harness', 'none')),
    source TEXT NOT NULL CHECK (source IN ('regression', 'flaky')),
    first_bad TEXT,
    fixing_commit TEXT,
    failure_output TEXT,
    remedy_ticket TEXT,
    PRIMARY KEY (close_seq, check_name, source)
) WITHOUT ROWID;
INSERT INTO check_fix_outcomes_new
    SELECT close_seq, check_name, ticket, at, outcome, source, first_bad, fixing_commit,
           failure_output, remedy_ticket
    FROM check_fix_outcomes;
DROP TABLE check_fix_outcomes;
ALTER TABLE check_fix_outcomes_new RENAME TO check_fix_outcomes;
CREATE INDEX check_fix_outcomes_by_check ON check_fix_outcomes (check_name, at);
CREATE INDEX check_fix_outcomes_by_time ON check_fix_outcomes (at);
CREATE INDEX check_fix_outcomes_by_ticket ON check_fix_outcomes (ticket);
CREATE INDEX check_fix_outcomes_pending_remedy
    ON check_fix_outcomes (close_seq, check_name) WHERE remedy_ticket = '';
