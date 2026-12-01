-- The unclaimed interval after a landing was refused during a freeze. The interval
-- can include dispatch time after the freeze ends. Read the latest metadata change
-- at release so a second freeze refusal also counts when the marker was already set.
CREATE VIEW landing_freeze_retries AS
SELECT released.ticket, released.at AS released_at, next.at AS finished_at,
       json_extract(next.change, '$.status[1]') AS next_status
FROM history released
LEFT JOIN history next ON next.ticket = released.ticket AND next.seq = (
    SELECT h.seq FROM history h
    WHERE h.ticket = released.ticket AND h.seq > released.seq
      AND json_type(h.change, '$.status[1]') = 'text'
      AND json_extract(h.change, '$.status[1]') != 'open'
    ORDER BY h.seq LIMIT 1
)
WHERE json_extract(released.change, '$.status[0]') = 'in_progress'
  AND json_extract(released.change, '$.status[1]') = 'open'
  AND (
      SELECT json_type(h.change, '$.metadata[1].landing_retry')
      FROM history h
      WHERE h.ticket = released.ticket AND h.seq <= released.seq
        AND json_type(h.change, '$.metadata[1]') = 'object'
      ORDER BY h.seq DESC LIMIT 1
  ) = 'true';
