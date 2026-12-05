CREATE TABLE stock_purchase_limits (
    hours INTEGER PRIMARY KEY CHECK (hours IN (24, 72, 168, 720)),
    limit_minor INTEGER NOT NULL CHECK (limit_minor > 0),
    spent TEXT NOT NULL DEFAULT '0',
    exceeded INTEGER NOT NULL DEFAULT 0 CHECK (exceeded IN (0, 1)),
    limit_changed_at TEXT
);

INSERT INTO stock_purchase_limits (hours, limit_minor) VALUES
    (24, 2500000), (72, 6000000), (168, 12500000), (720, 35000000);

CREATE TRIGGER stock_purchase_limit_can_only_decrease
BEFORE UPDATE OF limit_minor ON stock_purchase_limits
WHEN NEW.limit_minor > OLD.limit_minor
BEGIN
    SELECT RAISE(ABORT, 'Stock purchase limits can only be lowered');
END;

CREATE TABLE stock_purchase_limit_monitor (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    source_revision INTEGER NOT NULL DEFAULT 0,
    evaluated_revision INTEGER NOT NULL DEFAULT -1,
    last_checked_at TEXT,
    next_check_at TEXT
);

INSERT INTO stock_purchase_limit_monitor (singleton) VALUES (1);

CREATE TABLE stock_purchase_alerts (
    id TEXT NOT NULL PRIMARY KEY,
    occurred_at TEXT NOT NULL,
    windows TEXT NOT NULL,
    acknowledged_at TEXT,
    notification_status TEXT NOT NULL DEFAULT 'pending'
        CHECK (notification_status IN ('pending', 'submitted', 'failed'))
);
CREATE INDEX stock_purchase_alerts_unread ON stock_purchase_alerts (occurred_at, id)
    WHERE acknowledged_at IS NULL;
CREATE INDEX stock_purchase_alerts_pending ON stock_purchase_alerts (occurred_at, id)
    WHERE notification_status = 'pending';

CREATE INDEX stock_purchase_activity_date ON activities (activity_date)
    WHERE status = 'POSTED' AND currency = 'RUB';

-- The writer evaluates the final state of the entire transaction once. These
-- triggers also cover imports, account deletes, and direct writes by maintenance.
CREATE TRIGGER stock_purchase_activity_insert AFTER INSERT ON activities
WHEN NEW.status = 'POSTED' AND NEW.currency = 'RUB' AND NEW.asset_id IS NOT NULL
 AND (NEW.activity_type = 'BUY' OR NEW.activity_type_override = 'BUY')
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_activity_update
AFTER UPDATE OF activity_type, activity_type_override, status, currency, activity_date,
                quantity, unit_price, amount, fee, asset_id ON activities
WHEN (OLD.status = 'POSTED' AND OLD.currency = 'RUB' AND OLD.asset_id IS NOT NULL
      AND (OLD.activity_type = 'BUY' OR OLD.activity_type_override = 'BUY'))
  OR (NEW.status = 'POSTED' AND NEW.currency = 'RUB' AND NEW.asset_id IS NOT NULL
      AND (NEW.activity_type = 'BUY' OR NEW.activity_type_override = 'BUY'))
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_activity_delete AFTER DELETE ON activities
WHEN OLD.status = 'POSTED' AND OLD.currency = 'RUB' AND OLD.asset_id IS NOT NULL
 AND (OLD.activity_type = 'BUY' OR OLD.activity_type_override = 'BUY')
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_asset_update AFTER UPDATE OF kind, instrument_type ON assets
WHEN (OLD.kind IS NOT NEW.kind OR OLD.instrument_type IS NOT NEW.instrument_type)
 AND EXISTS (SELECT 1 FROM activities WHERE asset_id = NEW.id AND status = 'POSTED'
             AND currency = 'RUB' AND (activity_type = 'BUY' OR activity_type_override = 'BUY'))
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;
