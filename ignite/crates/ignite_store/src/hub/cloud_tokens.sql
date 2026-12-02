-- Cloud workers' one-time exchange codes and the tokens a session trades its code for
-- (`cloud_tokens.rs`). Only each secret's SHA-256 is stored.
CREATE TABLE cloud_tokens (
  hash         TEXT PRIMARY KEY,         -- lowercase hex SHA-256 of the code or token
  scope        TEXT NOT NULL,            -- code|work|report
  ticket       TEXT NOT NULL,
  session      TEXT,                     -- the cloud session; NULL for a code not yet registered
  code         TEXT,                     -- for a token, the hash of the code it was traded for
  created_at   TEXT NOT NULL,
  expires_at   TEXT NOT NULL,
  used_at      TEXT,                     -- a code: when it was traded; a report token: when its transcript arrived
  revoked_at   TEXT,
  digest_bytes INTEGER NOT NULL DEFAULT 0 -- a report token: the digest text stored with it
) WITHOUT ROWID;
CREATE INDEX cloud_tokens_ticket ON cloud_tokens(ticket, scope);
CREATE INDEX cloud_tokens_code ON cloud_tokens(code);

-- The token use of each model request a cloud session reported, counted once per request.
CREATE TABLE cloud_usage (
  session TEXT NOT NULL,
  request TEXT NOT NULL,
  ticket TEXT NOT NULL,
  model TEXT NOT NULL,
  at TEXT NOT NULL,
  input_tokens INTEGER NOT NULL,
  output_tokens INTEGER NOT NULL,
  cache_creation_input_tokens INTEGER NOT NULL,
  cache_read_input_tokens INTEGER NOT NULL,
  stored_at TEXT NOT NULL,
  PRIMARY KEY (session, request)
) WITHOUT ROWID;
CREATE INDEX cloud_usage_ticket ON cloud_usage(ticket);

-- The trigger that revokes tokens when a ticket's work ends is created by
-- `cloud_tokens::create_revoke_trigger`.
