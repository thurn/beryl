-- The last progress report an attached `ignite` command of a cloud session sent with its work
-- token (`cloud_tokens::record_progress`): when the hub received it, by the hub's clock, and the
-- verb that sent it. The cloud launcher counts a recent one as the session's activity, since a
-- session's transcript is silent while its shell waits on a long check or landing.
ALTER TABLE cloud_tokens ADD COLUMN progress_at TEXT;
ALTER TABLE cloud_tokens ADD COLUMN progress_verb TEXT;
