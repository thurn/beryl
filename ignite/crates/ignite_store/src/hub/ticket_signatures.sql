-- Every report the hub files by itself looks up the tickets with its signature, open and
-- closed, so that a sighting a closed ticket already holds is not filed again. Without this
-- index each report scanned every ticket.
CREATE INDEX tickets_signature ON tickets(json_extract(metadata, '$.ignite_signature'))
  WHERE json_extract(metadata, '$.ignite_signature') IS NOT NULL;
