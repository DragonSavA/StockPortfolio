use std::sync::Arc;

use diesel::prelude::*;
use diesel::sql_types::{Bool, Nullable, Text};
use uuid::Uuid;
use wealthfolio_core::assets::finrange::{normalize_ticker, FinrangeDetails, INDUSTRY_TAXONOMY};
use wealthfolio_core::errors::Result;
use wealthfolio_core::taxonomies::NewAssetTaxonomyAssignment;

use crate::db::{get_connection, DbPool, WriteHandle};
use crate::errors::StorageError;
use crate::schema::{asset_logos, asset_taxonomy_assignments, taxonomy_categories};
use crate::taxonomies::{AssetTaxonomyAssignmentDB, NewAssetTaxonomyAssignmentDB};

use super::AssetLogoDB;

pub struct FinrangeRepository {
    pool: Arc<DbPool>,
    writer: WriteHandle,
}

#[derive(QueryableByName)]
pub struct PendingFinrangeAsset {
    #[diesel(sql_type = Text)]
    pub asset_id: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub ticker: Option<String>,
    #[diesel(sql_type = Bool)]
    pub fetch_logo: bool,
    #[diesel(sql_type = Bool)]
    pub fetch_industry: bool,
}

#[derive(Default)]
pub struct FinrangeChanges {
    pub logo: bool,
    pub industry: bool,
}

impl FinrangeRepository {
    pub fn new(pool: Arc<DbPool>, writer: WriteHandle) -> Self {
        Self { pool, writer }
    }

    pub fn next_pending(&self) -> Result<Option<PendingFinrangeAsset>> {
        let mut conn = get_connection(&self.pool)?;
        load_pending(&mut conn, None)
    }

    pub async fn finish(
        &self,
        pending: PendingFinrangeAsset,
        details: FinrangeDetails,
    ) -> Result<FinrangeChanges> {
        let asset_id = pending.asset_id.clone();
        let result = self
            .writer
            .exec_tx(move |tx| {
                let Some(current) = load_pending(tx.conn(), Some(&pending.asset_id))? else {
                    return Ok(FinrangeChanges::default());
                };
                remove_pending(tx.conn(), &current.asset_id)?;
                // Recheck identity and user edits under the same writer transaction as the insert.
                if pending.ticker.is_none() || current.ticker != pending.ticker {
                    return Ok(FinrangeChanges::default());
                }

                let mut changes = FinrangeChanges::default();
                if let Some(logo) = details
                    .logo
                    .filter(|logo| current.fetch_logo && logo.asset_id == current.asset_id)
                {
                    let db = AssetLogoDB::from(logo);
                    diesel::insert_into(asset_logos::table)
                        .values(&db)
                        .execute(tx.conn())
                        .map_err(StorageError::from)?;
                    tx.insert(&db)?;
                    changes.logo = true;
                }
                if let Some(category_id) = details
                    .industry_category_id
                    .filter(|_| current.fetch_industry)
                {
                    let category_exists = taxonomy_categories::table
                        .filter(taxonomy_categories::taxonomy_id.eq(INDUSTRY_TAXONOMY))
                        .filter(taxonomy_categories::id.eq(category_id))
                        .select(taxonomy_categories::id)
                        .first::<String>(tx.conn())
                        .optional()
                        .map_err(StorageError::from)?
                        .is_some();
                    if category_exists {
                        let assignment: NewAssetTaxonomyAssignmentDB = NewAssetTaxonomyAssignment {
                            id: Some(Uuid::new_v4().to_string()),
                            asset_id: current.asset_id,
                            taxonomy_id: INDUSTRY_TAXONOMY.to_string(),
                            category_id: category_id.to_string(),
                            weight: 10000,
                            source: "finrange".into(),
                        }
                        .into();
                        let stored = diesel::insert_into(asset_taxonomy_assignments::table)
                            .values(&assignment)
                            .returning(AssetTaxonomyAssignmentDB::as_returning())
                            .get_result(tx.conn())
                            .map_err(StorageError::from)?;
                        tx.update(&stored)?;
                        changes.industry = true;
                    }
                }
                Ok(changes)
            })
            .await;
        if result.is_err() {
            // A rejected optional write must not send the same network request in a loop.
            self.writer
                .exec(move |conn| remove_pending(conn, &asset_id))
                .await?;
        }
        result
    }
}

fn load_pending(
    conn: &mut SqliteConnection,
    asset_id: Option<&str>,
) -> Result<Option<PendingFinrangeAsset>> {
    let result = diesel::sql_query(
        "SELECT pending.asset_id,
                CASE WHEN a.kind = 'INVESTMENT'
                          AND COALESCE(a.instrument_type, 'EQUITY') = 'EQUITY'
                          AND (UPPER(a.instrument_exchange_mic) = 'MISX' OR
                               (COALESCE(a.instrument_exchange_mic, '') = '' AND a.quote_ccy = 'RUB'))
                     THEN COALESCE(NULLIF(a.instrument_symbol, ''), a.display_code)
                END AS ticker,
                pending.fetch_logo AND NOT EXISTS (
                    SELECT 1 FROM asset_logos WHERE asset_id = a.id
                ) AS fetch_logo,
                pending.fetch_industry AND NOT EXISTS (
                    SELECT 1 FROM asset_taxonomy_assignments WHERE asset_id = a.id AND taxonomy_id = ?
                ) AS fetch_industry
         FROM finrange_asset_details_pending AS pending
         JOIN assets AS a ON a.id = pending.asset_id
         WHERE (? IS NULL OR pending.asset_id = ?)
         ORDER BY pending.rowid LIMIT 1",
    )
    .bind::<Text, _>(INDUSTRY_TAXONOMY)
    .bind::<Nullable<Text>, _>(asset_id)
    .bind::<Nullable<Text>, _>(asset_id)
    .get_result::<PendingFinrangeAsset>(conn)
    .optional()
    .map_err(StorageError::from)?;
    Ok(result.map(|mut pending| {
        pending.ticker = pending.ticker.as_deref().and_then(normalize_ticker);
        pending
    }))
}

fn remove_pending(conn: &mut SqliteConnection, asset_id: &str) -> Result<()> {
    diesel::sql_query("DELETE FROM finrange_asset_details_pending WHERE asset_id = ?")
        .bind::<Text, _>(asset_id)
        .execute(conn)
        .map_err(StorageError::from)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{create_pool, run_migrations, write_actor::spawn_writer, TestDir};
    use crate::{assets::AssetLogoRepository, taxonomies::TaxonomyRepository};
    use wealthfolio_core::assets::{AssetLogo, AssetLogoRepositoryTrait};
    use wealthfolio_core::taxonomies::TaxonomyRepositoryTrait;

    fn setup() -> (FinrangeRepository, TestDir) {
        std::env::set_var("CONNECT_API_URL", "http://test.local");
        let dir = TestDir::new();
        let path = dir.path().join("test.db").to_string_lossy().to_string();
        run_migrations(&path).unwrap();
        let pool = create_pool(&path).unwrap();
        let writer = spawn_writer((*pool).clone()).unwrap();
        (FinrangeRepository::new(pool, writer), dir)
    }

    fn logo(asset_id: &str, hash: &str) -> AssetLogo {
        let now = chrono::Utc::now().to_rfc3339();
        AssetLogo {
            asset_id: asset_id.to_string(),
            mime_type: "image/png".to_string(),
            data_base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==".into(),
            sha256: hash.to_string(),
            width: 1,
            height: 1,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    #[tokio::test]
    async fn queues_new_moex_assets_even_in_a_bulk_insert_and_consumes_failures() {
        let (repo, _dir) = setup();
        let mut conn = get_connection(&repo.pool).unwrap();
        diesel::sql_query(
            "INSERT INTO assets (id, kind, quote_mode, quote_ccy, instrument_type,
                                  instrument_symbol, instrument_exchange_mic, display_code)
             VALUES ('first', 'INVESTMENT', 'MARKET', 'RUB', 'EQUITY', 'GAZP', 'MISX', 'GAZP'),
                    ('second', 'INVESTMENT', 'MANUAL', 'RUB', NULL, NULL, NULL, 'SBER'),
                    ('third', 'INVESTMENT', 'MARKET', 'RUB', 'EQUITY', 'LKOH', 'MISX', 'LKOH'),
                    ('external', 'INVESTMENT', 'MARKET', 'RUB', 'EQUITY', 'SBER', 'XNAS', 'SBER'),
                    ('bond', 'INVESTMENT', 'MARKET', 'RUB', 'BOND', 'BOND', 'MISX', 'BOND'),
                    ('cash', 'FX', 'MARKET', 'RUB', 'FX', 'USD', NULL, 'USD')",
        )
        .execute(&mut conn)
        .unwrap();
        drop(conn);

        let first = repo.next_pending().unwrap().unwrap();
        assert_eq!(first.ticker.as_deref(), Some("GAZP"));
        let result = repo
            .finish(
                first,
                FinrangeDetails {
                    logo: None,
                    industry_category_id: Some("101020"),
                },
            )
            .await
            .unwrap();
        assert!(!result.logo);
        assert!(result.industry);
        let taxonomy = TaxonomyRepository::new(repo.pool.clone(), repo.writer.clone());
        let assignments = taxonomy.get_asset_assignments("first").unwrap();
        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].category_id, "101020");
        assert_eq!(assignments[0].source, "finrange");

        let second = repo.next_pending().unwrap().unwrap();
        assert_eq!(second.ticker.as_deref(), Some("SBER"));
        let result = repo
            .finish(
                second,
                FinrangeDetails {
                    logo: Some(logo("second", "finrange")),
                    industry_category_id: Some("absent-then-added"),
                },
            )
            .await
            .unwrap();
        assert!(result.logo && !result.industry);
        let logos = AssetLogoRepository::new(repo.pool.clone(), repo.writer.clone());
        assert_eq!(logos.get("second").unwrap().unwrap().sha256, "finrange");

        let third = repo.next_pending().unwrap().unwrap();
        let result = repo
            .finish(third, FinrangeDetails::default())
            .await
            .unwrap();
        assert!(!result.logo && !result.industry);
        assert!(repo.next_pending().unwrap().is_none());
    }

    #[tokio::test]
    async fn late_enrichment_respects_manual_assignments_and_explicit_logo_reset() {
        let (repo, _dir) = setup();
        let mut conn = get_connection(&repo.pool).unwrap();
        diesel::sql_query(
            "INSERT INTO assets (id, kind, quote_mode, quote_ccy, instrument_type,
                                  instrument_symbol, instrument_exchange_mic)
             VALUES ('gazp', 'INVESTMENT', 'MARKET', 'RUB', 'EQUITY', 'GAZP', 'MISX'),
                    ('sber', 'INVESTMENT', 'MARKET', 'RUB', 'EQUITY', 'SBER', 'MISX')",
        )
        .execute(&mut conn)
        .unwrap();
        drop(conn);
        let logos = AssetLogoRepository::new(repo.pool.clone(), repo.writer.clone());
        let taxonomy = TaxonomyRepository::new(repo.pool.clone(), repo.writer.clone());

        let gazp = repo.next_pending().unwrap().unwrap();
        logos.upsert(logo("gazp", "manual")).await.unwrap();
        taxonomy
            .upsert_assignment(NewAssetTaxonomyAssignment {
                asset_id: "gazp".into(),
                taxonomy_id: INDUSTRY_TAXONOMY.into(),
                category_id: "551020".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let result = repo
            .finish(
                gazp,
                FinrangeDetails {
                    logo: Some(logo("gazp", "auto")),
                    industry_category_id: Some("101020"),
                },
            )
            .await
            .unwrap();
        assert!(!result.logo && !result.industry);
        assert_eq!(logos.get("gazp").unwrap().unwrap().sha256, "manual");
        let assignments = taxonomy.get_asset_assignments("gazp").unwrap();
        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].category_id, "551020");

        let sber = repo.next_pending().unwrap().unwrap();
        logos.upsert(logo("sber", "manual")).await.unwrap();
        logos.delete("sber").await.unwrap();
        let result = repo
            .finish(
                sber,
                FinrangeDetails {
                    logo: Some(logo("sber", "auto")),
                    industry_category_id: Some("401010"),
                },
            )
            .await
            .unwrap();
        assert!(!result.logo);
        assert!(result.industry);
        assert!(logos.get("sber").unwrap().is_none());
        assert!(repo.next_pending().unwrap().is_none());
    }
}
