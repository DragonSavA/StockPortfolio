ALTER TABLE stock_purchase_limit_monitor ADD COLUMN missing_currencies TEXT NOT NULL DEFAULT '[]';
UPDATE stock_purchase_limit_monitor SET evaluated_revision = -1 WHERE singleton = 1;

-- Re-evaluate the same rolling windows for purchases in any currency.
DROP TRIGGER stock_purchase_entry_provenance_update;
DROP TRIGGER stock_purchase_activity_insert;
DROP TRIGGER stock_purchase_activity_update;
DROP TRIGGER stock_purchase_activity_delete;
DROP TRIGGER stock_purchase_asset_update;
DROP INDEX stock_purchase_activity_date;

CREATE INDEX stock_purchase_activity_date ON activities (activity_date)
    WHERE status = 'POSTED';

-- The writer evaluates the final state of the entire transaction once. These
-- triggers also cover imports, account deletes, and direct writes by maintenance.
CREATE TRIGGER stock_purchase_activity_insert AFTER INSERT ON activities
WHEN NEW.status = 'POSTED' AND NEW.asset_id IS NOT NULL
 AND (NEW.activity_type = 'BUY' OR NEW.activity_type_override = 'BUY')
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_activity_update
AFTER UPDATE OF activity_type, activity_type_override, status, currency, activity_date,
                quantity, unit_price, amount, fee, asset_id, created_at, source_system, import_run_id ON activities
WHEN (OLD.status = 'POSTED' AND OLD.asset_id IS NOT NULL
      AND (OLD.activity_type = 'BUY' OR OLD.activity_type_override = 'BUY'))
  OR (NEW.status = 'POSTED' AND NEW.asset_id IS NOT NULL
      AND (NEW.activity_type = 'BUY' OR NEW.activity_type_override = 'BUY'))
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_activity_delete AFTER DELETE ON activities
WHEN OLD.status = 'POSTED' AND OLD.asset_id IS NOT NULL
 AND (OLD.activity_type = 'BUY' OR OLD.activity_type_override = 'BUY')
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_asset_update AFTER UPDATE OF kind, instrument_type ON assets
WHEN (OLD.kind IS NOT NEW.kind OR OLD.instrument_type IS NOT NEW.instrument_type)
 AND EXISTS (SELECT 1 FROM activities WHERE asset_id = NEW.id AND status = 'POSTED'
             AND (activity_type = 'BUY' OR activity_type_override = 'BUY'))
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

-- Recheck eligible purchases when their cached ruble rates change.
CREATE TRIGGER stock_purchase_fx_insert AFTER INSERT ON quotes
WHEN NEW.asset_id IN (SELECT id FROM assets WHERE kind = 'FX' AND (instrument_symbol = 'RUB' OR quote_ccy = 'RUB'))
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_fx_update AFTER UPDATE OF close, day, source, timestamp, asset_id ON quotes
WHEN NEW.asset_id IN (SELECT id FROM assets WHERE kind = 'FX' AND (instrument_symbol = 'RUB' OR quote_ccy = 'RUB')) OR OLD.asset_id IN (SELECT id FROM assets WHERE kind = 'FX' AND (instrument_symbol = 'RUB' OR quote_ccy = 'RUB'))
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_fx_delete AFTER DELETE ON quotes
WHEN OLD.asset_id IN (SELECT id FROM assets WHERE kind = 'FX' AND (instrument_symbol = 'RUB' OR quote_ccy = 'RUB'))
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_fx_asset_delete AFTER DELETE ON assets
WHEN OLD.kind = 'FX' AND (OLD.instrument_symbol = 'RUB' OR OLD.quote_ccy = 'RUB')
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;
