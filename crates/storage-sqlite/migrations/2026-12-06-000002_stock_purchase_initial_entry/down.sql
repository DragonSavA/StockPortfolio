DROP TRIGGER stock_purchase_entry_provenance_update;
DROP TRIGGER stock_purchase_initial_entry_start;
ALTER TABLE stock_purchase_limit_monitor DROP COLUMN initial_entry_started_at;
ALTER TABLE stock_purchase_alerts DROP COLUMN superseded;
UPDATE stock_purchase_limit_monitor SET evaluated_revision = -1;
