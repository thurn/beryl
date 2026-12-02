-- A reservation of the cloud that `ignite fleet cloud launch <ticket>` made, which the launcher
-- is given before the cloud policy is read, and when the launcher minted its code.
ALTER TABLE reservations ADD COLUMN manual INTEGER NOT NULL DEFAULT 0;
ALTER TABLE reservations ADD COLUMN launched_at TEXT;
