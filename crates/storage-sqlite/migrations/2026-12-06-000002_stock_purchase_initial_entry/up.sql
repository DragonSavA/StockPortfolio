ALTER TABLE stock_purchase_limit_monitor ADD COLUMN initial_entry_started_at TEXT;

UPDATE stock_purchase_limit_monitor
SET initial_entry_started_at = (
    SELECT recorded_at FROM (
        SELECT created_at AS recorded_at FROM activities
        UNION ALL
        SELECT COALESCE(applied_at, finished_at) AS recorded_at FROM import_runs
        WHERE source_system = 'csv' COLLATE NOCASE
          AND status = 'APPLIED'
          AND CASE WHEN json_valid(summary) THEN json_extract(summary, '$.inserted') > 0 ELSE 0 END
    )
    WHERE julianday(recorded_at) IS NOT NULL
    ORDER BY julianday(recorded_at), recorded_at
    LIMIT 1
), evaluated_revision = -1
WHERE singleton = 1;

-- An unsuccessful import never inserts rows. A successful batch starts the
-- same window as the first manual save, in the same transaction.
CREATE TRIGGER stock_purchase_initial_entry_start AFTER INSERT ON activities
WHEN (SELECT initial_entry_started_at FROM stock_purchase_limit_monitor WHERE singleton = 1) IS NULL
BEGIN
    UPDATE stock_purchase_limit_monitor
    SET initial_entry_started_at = NEW.created_at, source_revision = source_revision + 1
    WHERE singleton = 1;
END;

CREATE TRIGGER stock_purchase_entry_provenance_update
AFTER UPDATE OF created_at, source_system, import_run_id ON activities
WHEN NEW.status = 'POSTED' AND NEW.currency = 'RUB' AND NEW.asset_id IS NOT NULL
 AND (NEW.activity_type = 'BUY' OR NEW.activity_type_override = 'BUY')
 AND (OLD.created_at IS NOT NEW.created_at OR OLD.source_system IS NOT NEW.source_system
      OR OLD.import_run_id IS NOT NEW.import_run_id)
BEGIN
    UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1 WHERE singleton = 1;
END;

-- Previously queued alerts contain totals evaluated using the old rules.
-- Retain them in the journal and rebuild the active warning from eligible buys.
ALTER TABLE stock_purchase_alerts ADD COLUMN superseded INTEGER NOT NULL DEFAULT 0
    CHECK (superseded IN (0, 1));
UPDATE stock_purchase_alerts SET superseded = 1
WHERE acknowledged_at IS NULL OR notification_status = 'pending';
