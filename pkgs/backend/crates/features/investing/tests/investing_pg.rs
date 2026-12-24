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

#[tokio::test]
async fn price_history_since_groups_and_orders() {
    let Some(db) = get_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };
    let inv = Investing::new(db.clone());

    // Tạo một mapping (symbol) mẫu; id của mapping dùng làm symbol_id cho price_history.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mapping_id: i32 = 90000 + (now % 10000) as i32;
    sea_orm::ConnectionTrait::execute(
        &db,
        sea_orm::Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Postgres,
            "INSERT INTO ohcl_mapping_product_in_store_to_symbol
                 (id, store, product_name, layer)
             VALUES ($1, 1, 'TEST GOLD', 0)
             ON CONFLICT (id) DO NOTHING"
                .to_string(),
            vec![sea_orm::Value::Int(Some(mapping_id))],
        ),
    )
    .await
    .unwrap();

    // 7 điểm lịch sử: cũ nhất đến mới nhất (1 ngày cách nhau), buy tăng dần.
    for i in 0..7i32 {
        sea_orm::ConnectionTrait::execute(
            &db,
            sea_orm::Statement::from_sql_and_values(
                sea_orm::DatabaseBackend::Postgres,
                "INSERT INTO ohcl_price_history (symbol_id, buy, sell, created_at, updated_at)
                 VALUES ($1, $2, $3, NOW() - make_interval(days => $4), NOW())
                 ON CONFLICT DO NOTHING"
                    .to_string(),
                vec![
                    sea_orm::Value::Int(Some(mapping_id)),
                    sea_orm::Value::Float(Some((150_000_000 + i * 100_000) as f32)),
                    sea_orm::Value::Float(Some((152_000_000 + i * 100_000) as f32)),
                    sea_orm::Value::Int(Some(7 - i)),
                ],
            ),
        )
        .await
        .unwrap();
    }

    let since = chrono::Utc::now() - chrono::Duration::days(8);
    let map = inv
        .list_price_history_since(4, &[mapping_id], since)
        .await
        .unwrap();

    let points = map.get(&mapping_id).expect("symbol có lịch sử");
    assert_eq!(points.len(), 7);
    // order asc theo created_at → buy tăng dần; timestamp không giảm
    for w in points.windows(2) {
        assert!(w[0].1 < w[1].1, "buy tăng dần theo thời gian");
        assert!(w[0].0 <= w[1].0, "timestamp không giảm");
    }

    // filter since cắt bớt: chỉ lấy 1 ngày về trước thì còn <= 1 điểm
    let since1 = chrono::Utc::now() - chrono::Duration::days(1);
    let map1 = inv
        .list_price_history_since(4, &[mapping_id], since1)
        .await
        .unwrap();
    let points1 = map1.get(&mapping_id).cloned().unwrap_or_default();
    assert!(
        points1.len() <= 1,
        "since 1 ngày để lại <= 1 điểm, nhận {:?}",
        points1
    );

    // mã không tồn tại → rỗng, không panic
    assert!(
        inv.list_price_history_since(4, &[999999], since)
            .await
            .unwrap()
            .is_empty()
    );

    sea_orm::ConnectionTrait::execute(
        &db,
        sea_orm::Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Postgres,
            "DELETE FROM ohcl_price_history WHERE symbol_id = $1;
             DELETE FROM ohcl_mapping_product_in_store_to_symbol WHERE id = $1;
             ON CONFLICT DO NOTHING"
                .to_string(),
            vec![sea_orm::Value::Int(Some(mapping_id))],
        ),
    )
    .await
    .unwrap();
}
