-- A landings-only emergency refused this lease's last attempt to land.
ALTER TABLE trees ADD COLUMN landing_refused_by_freeze INTEGER NOT NULL DEFAULT 0;
