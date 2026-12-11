-- Schema version 32. The last probe turn that passed for each CLI app, with the identity of the
-- CLI program it ran (its resolved path, size and modification time). A restarted daemon offers
-- the app's slots at once when the program is unchanged and the pass is recent, instead of
-- withholding them until a new probe passes.
CREATE TABLE cli_probes (
    app TEXT PRIMARY KEY,
    program TEXT NOT NULL,
    passed_at TEXT NOT NULL
);
