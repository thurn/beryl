-- Each check's runs, failures and median cost as they stood at the start of the day it was
-- last written (`day`, days since the Unix epoch in UTC). Tip verification scores its checks
-- from these, so a round's own results do not reorder the next round's selection until the
-- next day (see `checks::stats_range`).
ALTER TABLE check_stats ADD COLUMN day INTEGER NOT NULL DEFAULT 0;
ALTER TABLE check_stats ADD COLUMN day_runs INTEGER NOT NULL DEFAULT 0;
ALTER TABLE check_stats ADD COLUMN day_failures INTEGER NOT NULL DEFAULT 0;
ALTER TABLE check_costs ADD COLUMN day INTEGER NOT NULL DEFAULT 0;
ALTER TABLE check_costs ADD COLUMN day_median REAL;
ALTER TABLE check_costs ADD COLUMN day_unit TEXT;
