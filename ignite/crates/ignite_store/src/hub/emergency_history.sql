-- Each change to the emergency pause, which the hub otherwise keeps only as its current state in
-- one `meta` row. During an incident three cloud landings reached `staging` through a
-- landings-only emergency, and nobody could tell afterwards whether the emergency had been in
-- force at the hub at those moments. `ignite emergency history` lists these rows.
CREATE TABLE emergency_history (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    -- `declare`, `renew`, `allow`, `adopt`, `end` or `impose`.
    kind TEXT NOT NULL,
    ticket TEXT,
    session TEXT,
    detail TEXT NOT NULL DEFAULT ''
);
