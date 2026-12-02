-- The bytes of saved work a cloud work token has sent as git bundles, which
-- `cloud_tokens::add_bundle_bytes` caps. The same migration replaces the trigger that ends a
-- ticket's cloud tokens (`cloud_tokens::replace_revoke_trigger`), so that a ticket passing to
-- another assignee ends them too.
ALTER TABLE cloud_tokens ADD COLUMN bundle_bytes INTEGER NOT NULL DEFAULT 0;
