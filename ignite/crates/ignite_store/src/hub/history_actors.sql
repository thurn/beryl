-- Upkeep asks whether the session that closed an automatic ticket changed any other ticket
-- between claiming and closing it (`filing_loops.rs` in the hub). Without this index each such
-- question scanned the whole changelog.
CREATE INDEX history_actor ON history(actor, seq);
