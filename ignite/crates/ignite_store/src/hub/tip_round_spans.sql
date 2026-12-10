-- Each family's phases in a tip round (docs/ignite.md, "How long a round takes"): `round` is the
-- `tip_rounds` row, `phase` one of `waiting`, `listing`, `building`, `checksbefore` and
-- `checksafter`, and the times are seconds from the round's start. `tip_rounds` holds only sums
-- over families that ran at once, so the dashboard draws a round over time from these. Rows of
-- rounds older than 30 days are deleted when a round is recorded (see `tip_rounds::record`).
CREATE TABLE tip_round_spans (
    round INTEGER NOT NULL,
    family TEXT NOT NULL,
    phase TEXT NOT NULL,
    start_s REAL NOT NULL,
    end_s REAL NOT NULL
);
CREATE INDEX tip_round_spans_by_round ON tip_round_spans (round);
