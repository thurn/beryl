-- Schema version 31. Indexes `results` by time and finished `handles` by finish time so
-- periodic pruning deletes expired rows in small batches without scanning the whole table.

CREATE INDEX results_by_at ON results (at);
CREATE INDEX handles_by_finished_at ON handles (finished_at) WHERE state != 'running';
