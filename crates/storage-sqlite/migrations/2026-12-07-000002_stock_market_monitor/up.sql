CREATE TABLE stock_market_monitor (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    interval_hours INTEGER NOT NULL DEFAULT 1 CHECK (interval_hours IN (1, 3, 6, 12, 24)),
    threshold_bp INTEGER NOT NULL DEFAULT 1000 CHECK (threshold_bp BETWEEN 1 AND 100000),
    last_attempt INTEGER,
    last_success INTEGER,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    moex_retry_after INTEGER,
    last_failed INTEGER NOT NULL DEFAULT 0 CHECK (last_failed IN (0, 1))
);
INSERT INTO stock_market_monitor (id) VALUES (1);

CREATE TABLE stock_market_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    event_key TEXT NOT NULL UNIQUE,
    occurred_at INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('price_up', 'price_down', 'refresh_failed')),
    ticker TEXT,
    change_bp INTEGER,
    quote_board TEXT,
    quote_source TEXT,
    quote_time INTEGER,
    received_at INTEGER,
    notification_status TEXT NOT NULL DEFAULT 'pending'
        CHECK (notification_status IN ('pending', 'submitted', 'failed'))
);
