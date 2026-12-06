CREATE TABLE finrange_asset_details_pending (
    asset_id TEXT PRIMARY KEY NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    fetch_logo INTEGER NOT NULL DEFAULT 1,
    fetch_industry INTEGER NOT NULL DEFAULT 1
);

-- A single insertion point covers standalone assets, activities, and imports.
-- No existing assets are enqueued by the migration.
CREATE TRIGGER finrange_enqueue_asset
AFTER INSERT ON assets
WHEN NEW.kind = 'INVESTMENT'
 AND COALESCE(NEW.instrument_type, 'EQUITY') = 'EQUITY'
 AND (
    UPPER(NEW.instrument_exchange_mic) = 'MISX'
    OR (COALESCE(NEW.instrument_exchange_mic, '') = '' AND NEW.quote_ccy = 'RUB')
 )
BEGIN
    INSERT INTO finrange_asset_details_pending (asset_id) VALUES (NEW.id)
    ON CONFLICT (asset_id) DO NOTHING;
END;

-- An explicit removal must also win if it happens during a download.
CREATE TRIGGER finrange_keep_logo_removed
AFTER DELETE ON asset_logos
BEGIN
    UPDATE finrange_asset_details_pending SET fetch_logo = 0 WHERE asset_id = OLD.asset_id;
END;

CREATE TRIGGER finrange_keep_industry_removed
AFTER DELETE ON asset_taxonomy_assignments
WHEN OLD.taxonomy_id = 'industries_gics'
BEGIN
    UPDATE finrange_asset_details_pending SET fetch_industry = 0 WHERE asset_id = OLD.asset_id;
END;
