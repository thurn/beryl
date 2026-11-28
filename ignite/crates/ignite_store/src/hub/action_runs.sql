-- Runs of the dashboard's action buttons (`ignite_core::actions`): who asked, which machine
-- runs it, where it is, and each step's start and end, from which the dashboard estimates how
-- far along a later run of the same action is. `steps` is a JSON array of step times. `log`
-- holds the end of a finished run's output.
CREATE TABLE action_runs (
    id INTEGER PRIMARY KEY,
    action TEXT NOT NULL,
    machine TEXT NOT NULL,
    requested_by TEXT NOT NULL,
    requested_at TEXT NOT NULL,
    state TEXT NOT NULL,
    delivered_at TEXT,
    updated_at TEXT NOT NULL,
    commit_sha TEXT,
    steps TEXT NOT NULL DEFAULT '[]',
    finished_at TEXT,
    message TEXT,
    log TEXT
);

CREATE INDEX action_runs_by_action ON action_runs (action, id);
CREATE INDEX action_runs_unfinished ON action_runs (machine, state);
