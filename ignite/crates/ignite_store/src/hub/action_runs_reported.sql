-- Whether upkeep has looked at a finished run for a failure ticket (`action_schedule` in the
-- hub's upkeep). New runs are inserted with 0. The default of 1 marks the runs that finished
-- before this column existed as looked at, so the first pass after the upgrade files nothing
-- for failures that are already old.
ALTER TABLE action_runs ADD COLUMN reported INTEGER NOT NULL DEFAULT 1;
