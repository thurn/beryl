-- Handles handed back to a CLI worker during its current turn. A wait that returns
-- the result removes the row, and the turn's end removes any remaining rows.
CREATE TABLE cli_verb_results (
    handle TEXT PRIMARY KEY,
    session TEXT NOT NULL,
    turn INTEGER NOT NULL
);
CREATE INDEX cli_verb_results_by_turn ON cli_verb_results (session, turn);
