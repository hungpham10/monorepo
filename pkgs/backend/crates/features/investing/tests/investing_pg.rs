//! PG integration test cho investing (pattern token_pg): bỏ qua khi
//! không có DATABASE_URL. Cần schema ohcl_* (sql/postgres/08) + bảng
//! ohcl_bank_interest_rate; seed brokers không bắt buộc (skip nếu trống).

use investing::Investing;
use std::env;

async fn get_db() -> Option<sea_orm::DatabaseConnection> {
    let url = env::var("DATABASE_URL").ok()?;
    sea_orm::Database::connect(&url).await.ok()
}

#[tokio::test]
async fn bank_rates_roundtrip_and_broker_resolution() {
    let Some(db) = get_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };
    let inv = Investing::new(db.clone());

    let bank = format!(
        "TESTBANK{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    );
    sea_orm::ConnectionTrait::execute(
        &db,
        sea_orm::Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Postgres,
            "INSERT INTO ohcl_bank_interest_rate (bank, channel, rate_1, rate_12) VALUES ($1, 0, 1.5, 4.8) \
             ON CONFLICT (bank, channel) DO NOTHING"
                .to_string(),
            vec![sea_orm::Value::String(Some(Box::new(bank.clone())))],
        ),
    )
    .await
    .unwrap();

    let rows = inv.list_bank_rates(0, 5).await.unwrap();
    assert!(
        rows.iter()
            .any(|r| r.bank == bank && r.rate_12 == Some(4.8))
    );

    sea_orm::ConnectionTrait::execute(
        &db,
        sea_orm::Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Postgres,
            "DELETE FROM ohcl_bank_interest_rate WHERE bank = $1".to_string(),
            vec![sea_orm::Value::String(Some(Box::new(bank)))],
        ),
    )
    .await
    .unwrap();

    if let Ok(brokers) = inv.list_brokers(4, 0, 100, &None).await
        && !brokers.0.is_empty()
    {
        let resolutions = inv.list_resolutions(4).await.unwrap();
        assert!(!resolutions.is_empty());
    }
}
