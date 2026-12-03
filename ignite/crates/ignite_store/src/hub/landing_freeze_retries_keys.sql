-- A metadata change in the history now records only the keys that differ, so the latest
-- metadata change before a release may not mention `landing_retry` at all. Read the latest
-- change that names `landing_retry` on either side instead: an older row that copied both
-- whole maps names it on both sides while it is set, and a removal names it on the old side
-- with nothing (older rows) or null (newer rows) on the new side.
DROP VIEW landing_freeze_retries;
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
        AND (json_type(h.change, '$.metadata[0].landing_retry') IS NOT NULL
             OR json_type(h.change, '$.metadata[1].landing_retry') IS NOT NULL)
      ORDER BY h.seq DESC LIMIT 1
  ) = 'true';
