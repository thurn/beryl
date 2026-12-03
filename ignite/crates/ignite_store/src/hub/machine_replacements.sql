-- The ID of the machine that registered later under the same name, set on the older record.
-- `machine_replacement::backfill` fills it for names that already have several records.
ALTER TABLE machines ADD COLUMN replaced_by TEXT;
