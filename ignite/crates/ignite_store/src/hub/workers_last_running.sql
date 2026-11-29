-- The hub's time of the last heartbeat that reported a running command for this claim.
ALTER TABLE workers ADD COLUMN last_running_at TEXT;
