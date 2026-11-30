-- One recovery per reported revert. A ticket's latest landed_at can include several
-- visits to staging, so read the landing and claim events bounded by this revert.
CREATE VIEW landing_recoveries AS
WITH reverts AS (
    SELECT ticket, seq, at AS reverted_at,
           json_extract(change, '$.metadata[1].reverted.revert') AS revert,
           LEAD(seq) OVER by_ticket AS next_revert_seq,
           LEAD(at) OVER by_ticket AS next_reverted_at
    FROM history
    WHERE json_type(change, '$.metadata[1].reverted.revert') = 'text'
      AND json_extract(change, '$.metadata[0].reverted.revert')
          IS NOT json_extract(change, '$.metadata[1].reverted.revert')
    WINDOW by_ticket AS (PARTITION BY ticket ORDER BY seq)
)
SELECT r.ticket, r.revert, r.reverted_at,
       (SELECT json_extract(h.change, '$.landed_at[1]')
        FROM history h
        WHERE h.ticket = r.ticket AND h.seq < r.seq
          AND json_type(h.change, '$.landed_at[1]') = 'text'
        ORDER BY h.seq DESC LIMIT 1) AS previous_landed_at,
       (SELECT json_extract(h.change, '$.claimed_at[1]')
        FROM history h
        WHERE h.ticket = r.ticket AND h.seq > r.seq
          AND (terminal.seq IS NULL OR h.seq < terminal.seq)
          AND (r.next_revert_seq IS NULL OR h.seq < r.next_revert_seq)
          AND json_type(h.change, '$.claimed_at[1]') = 'text'
          AND json_extract(h.change, '$.status[1]') = 'in_progress'
        ORDER BY h.seq LIMIT 1) AS claimed_at,
       COALESCE(json_extract(terminal.change, '$.landed_at[1]'),
                terminal.at, r.next_reverted_at) AS finished_at,
       CASE WHEN json_type(terminal.change, '$.landed_at[1]') = 'text' THEN 'landed'
            WHEN terminal.seq IS NOT NULL THEN 'closed'
            WHEN r.next_revert_seq IS NOT NULL THEN 'superseded'
       END AS outcome
FROM reverts r
LEFT JOIN history terminal ON terminal.ticket = r.ticket AND terminal.seq = (
    SELECT h.seq FROM history h
    WHERE h.ticket = r.ticket AND h.seq > r.seq
      AND (r.next_revert_seq IS NULL OR h.seq < r.next_revert_seq)
      AND (json_type(h.change, '$.landed_at[1]') = 'text'
           OR json_extract(h.change, '$.status[1]') = 'closed')
    ORDER BY h.seq LIMIT 1
);
