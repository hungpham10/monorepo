//! Port của `Investing` (algorithm `models/src/entities/investing/mod.rs`)
//! cho stack mono: SeaORM 1.1, một `DatabaseConnection` thay cho
//! `Resolver` shard, cache `HashMap` thay cho `algorithm::LruCache`, và bỏ
//! Pine `BuiltinProvider` (compile/compute để phase sau cùng schemas/pine).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use sea_orm::sea_query::{Alias, Expr, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseConnection, DbErr, EntityTrait, JoinType,
    QueryFilter, QueryOrder, QuerySelect, RuntimeErr, Set, TransactionTrait,
};

use sea_orm::entity::prelude::DateTimeUtc;

use crate::entity::{
    BrokerLimitation, Brokers, MappingBrokerResolution, MappingProductInStoreToSymbol,
    PriceCurrent, PriceHistory, ProductAnchors, Products, Resolutions, StoreLocations, Stores,
    Symbols,
};
use crate::entity::{
    broker_limitation, brokers, mapping_broker_resolution, mapping_product_in_store_to_symbol,
    price_current, price_history, product_anchors, products, resolutions, store_locations, stores,
    symbols,
};

/// Cache tối giản thay `algorithm::LruCache` (không eviction theo capacity).
pub struct SimpleCache<K, V> {
    map: HashMap<K, V>,
}

impl<K, V> std::fmt::Debug for SimpleCache<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimpleCache")
            .field("len", &self.map.len())
            .finish()
    }
}

impl<K: Clone + Eq + std::hash::Hash, V: Clone> SimpleCache<K, V> {
    pub fn new(_capacity: usize) -> Self {
        Self {
            map: HashMap::new(),
        }
    }
    pub fn get(&self, key: &K) -> Option<V> {
        self.map.get(key).cloned()
    }
    pub fn put(&mut self, key: K, value: V) {
        self.map.insert(key, value);
    }
}

pub const TZ_OFFSET_SEC: i64 = 7 * 3600;

#[derive(Debug)]
pub struct Investing {
    db: DatabaseConnection,

    cache_broker_candlesticks_limit: Arc<std::sync::RwLock<SimpleCache<String, Option<i32>>>>,
    cache_broker_resolution: Arc<std::sync::RwLock<SimpleCache<(String, String), String>>>,
    cache_real_broker: Arc<std::sync::RwLock<SimpleCache<String, String>>>,
}

/// Giá đại diện của một tiệm trong một tỉnh: sản phẩm vàng chủ lực
/// (miếng/nhẫn/nguyên liệu, không phải trang sức) và giá mua/bán của nó.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ProvinceStorePrice {
    pub store_id: i32,
    pub store: String,
    pub product: String,
    pub buy: f32,
    pub sell: f32,
}

#[derive(Serialize, Deserialize)]
pub struct PaginatedStorePricesByProvince {
    pub province_prices_map: HashMap<String, Vec<ProvinceStorePrice>>,
    pub next_after: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Filter {
    pub from: i64,
    pub to: i64,
    pub interval: u64,
    pub after: i32,
    pub limit: u64,
    pub scopes: Vec<i32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Location {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub district: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub province: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<f32>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Store {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i32>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<Location>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub products: Option<ListProduct>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ListProduct {
    pub data: Vec<Product>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_after: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Product {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i32>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Price {
    pub buy: f32,
    pub sell: f32,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<(f32, f32)>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Symbol {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i32>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub stores: Option<Vec<Store>>,
}

impl Investing {
    pub fn new(db: DatabaseConnection) -> Self {
        Self {
            db,
            cache_real_broker: Arc::new(std::sync::RwLock::new(SimpleCache::new(10 * 32))),
            cache_broker_resolution: Arc::new(std::sync::RwLock::new(SimpleCache::new(10 * 32))),
            cache_broker_candlesticks_limit: Arc::new(std::sync::RwLock::new(SimpleCache::new(
                10 * 32,
            ))),
        }
    }
    fn dbt(&self, _tenant_id: i64) -> &DatabaseConnection {
        &self.db
    }
}

impl Investing {
    pub async fn convert_to_real_broker(
        &self,
        tenant_id: i64,
        broker: &String,
    ) -> Result<String, DbErr> {
        let cached_broker = self.cache_real_broker.read().unwrap().get(broker);
        match cached_broker {
            Some(real) => Ok(real),
            None => {
                let alias_table = Alias::new("real_broker");

                match Brokers::find()
                    .join_as(
                        JoinType::LeftJoin,
                        brokers::Entity::belongs_to(Brokers)
                            .from(brokers::Column::Alias)
                            .to(brokers::Column::Id)
                            .into(),
                        alias_table.clone(),
                    )
                    .select_only()
                    .column_as(brokers::Column::Name, "original")
                    .column_as(Expr::col((alias_table, brokers::Column::Name)), "real")
                    .filter(brokers::Column::Name.eq(broker.clone()))
                    .into_tuple::<(String, Option<String>)>()
                    .one(self.dbt(tenant_id))
                    .await?
                {
                    Some((_, Some(real))) => {
                        self.cache_real_broker
                            .write()
                            .unwrap()
                            .put(broker.to_string(), real.clone());
                        Ok(real)
                    }
                    Some((original, None)) => {
                        self.cache_real_broker
                            .write()
                            .unwrap()
                            .put(broker.to_string(), original.clone());
                        Ok(original)
                    }
                    None => Err(DbErr::Query(RuntimeErr::Internal(format!(
                        "Not found broker {broker}",
                    )))),
                }
            }
        }
    }
    pub async fn convert_to_broker_resolution(
        &self,
        tenant_id: i64,
        broker: &String,
        resolution: &String,
    ) -> Result<String, DbErr> {
        let cached_resolution = self
            .cache_broker_resolution
            .read()
            .unwrap()
            .get(&(broker.to_string(), resolution.to_string()));
        match cached_resolution {
            Some(resolution) => Ok(resolution),
            None => {
                let res: Option<String> = MappingBrokerResolution::find()
                    .join_rev(
                        JoinType::InnerJoin,
                        brokers::Entity::belongs_to(MappingBrokerResolution)
                            .from(brokers::Column::Id)
                            .to(mapping_broker_resolution::Column::BrokerId)
                            .into(),
                    )
                    .join_rev(
                        JoinType::InnerJoin,
                        resolutions::Entity::belongs_to(MappingBrokerResolution)
                            .from(resolutions::Column::Id)
                            .to(mapping_broker_resolution::Column::ResolutionId)
                            .into(),
                    )
                    .filter(brokers::Column::Name.eq(broker))
                    .filter(resolutions::Column::Resolution.eq(resolution))
                    .select_only()
                    .column(mapping_broker_resolution::Column::Resolution)
                    .into_tuple::<String>()
                    .one(self.dbt(tenant_id))
                    .await?;

                match res {
                    Some(res) => {
                        self.cache_broker_resolution
                            .write()
                            .unwrap()
                            .put((broker.to_string(), resolution.to_string()), res.clone());
                        Ok(res)
                    }
                    None => Err(DbErr::Query(RuntimeErr::Internal(format!(
                        "Resolution {} is not supported for {}",
                        resolution, broker
                    )))),
                }
            }
        }
    }
    pub async fn list_resolutions(&self, tenant_id: i64) -> Result<Vec<String>, DbErr> {
        // Query DB
        let res = Resolutions::find()
            .select_only()
            .column(resolutions::Column::Resolution)
            .into_tuple::<String>()
            .all(self.dbt(tenant_id))
            .await?;

        Ok(res)
    }
    pub async fn list_brokers(
        &self,
        tenant_id: i64,
        after: i32,
        limit: u64,
        user_id: &Option<String>,
    ) -> Result<(Vec<String>, i32), DbErr> {
        // cache broker theo id → name

        let mut query = Brokers::find()
            .filter(brokers::Column::Id.gt(after))
            .limit(limit);

        if user_id.is_none() {
            query = query
                .join_rev(
                    JoinType::LeftJoin,
                    broker_limitation::Entity::belongs_to(Brokers)
                        .from(broker_limitation::Column::BrokerId)
                        .to(brokers::Column::Id)
                        .into(),
                )
                .filter(
                    Condition::any()
                        .add(broker_limitation::Column::GuestInvisible.is_null())
                        .add(broker_limitation::Column::GuestInvisible.eq(false)),
                );
        }
        let items = query.all(self.dbt(tenant_id)).await?;

        let last_id = items.last().map(|it| it.id).unwrap_or(0);
        let names = items.into_iter().map(|it| it.name).collect();

        Ok((names, last_id))
    }
    pub async fn list_products(
        &self,
        tenant_id: i64,
        broker: &String,
    ) -> Result<Vec<String>, DbErr> {
        let res = Products::find()
            .join_rev(
                JoinType::InnerJoin,
                brokers::Entity::belongs_to(Products)
                    .from(brokers::Column::Id)
                    .to(products::Column::BrokerId)
                    .into(),
            )
            .filter(Condition::all().add(brokers::Column::Name.eq(broker)))
            .select_only()
            .column(products::Column::Name)
            .into_tuple::<String>()
            .all(self.dbt(tenant_id))
            .await?;

        Ok(res)
    }
    pub async fn get_product_id(&self, tenant_id: i64, product: &String) -> Result<i32, DbErr> {
        match Products::find()
            .select_only()
            .column(products::Column::Id)
            .filter(products::Column::Name.eq(product))
            .into_tuple::<i32>()
            .one(self.dbt(tenant_id))
            .await?
        {
            Some(id) => Ok(id),
            None => Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Not found product {product}",
            )))),
        }
    }
    pub async fn get_broker_id(&self, tenant_id: i64, broker: &String) -> Result<i32, DbErr> {
        match Brokers::find()
            .select_only()
            .column(brokers::Column::Id)
            .filter(brokers::Column::Name.eq(broker))
            .into_tuple::<i32>()
            .one(self.dbt(tenant_id))
            .await?
        {
            Some(id) => Ok(id),
            None => Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Not found broker {broker}",
            )))),
        }
    }
    pub async fn is_broker_enabled(&self, tenant_id: i64, broker: &String) -> Result<bool, DbErr> {
        Ok(Brokers::find()
            .filter(brokers::Column::Name.eq(broker))
            .one(self.dbt(tenant_id))
            .await?
            .is_some())
    }
    pub async fn is_product_enabled(
        &self,
        tenant_id: i64,
        product: &String,
        broker: &String,
    ) -> Result<bool, DbErr> {
        let res = Products::find()
            .join_rev(
                JoinType::InnerJoin,
                brokers::Entity::belongs_to(Products)
                    .from(brokers::Column::Id)
                    .to(products::Column::BrokerId)
                    .into(),
            )
            .filter(
                Condition::all()
                    .add(products::Column::Name.eq(product))
                    .add(brokers::Column::Name.eq(broker))
                    .add(products::Column::Enabled.eq(true)),
            )
            .one(self.dbt(tenant_id))
            .await?;

        let enabled = res.is_some();
        Ok(enabled)
    }
    pub async fn is_product_storing_data(
        &self,
        tenant_id: i64,
        product: &String,
        broker: &String,
    ) -> Result<bool, DbErr> {
        // @TODO: cache

        let res = Products::find()
            .join_rev(
                JoinType::InnerJoin,
                brokers::Entity::belongs_to(Products)
                    .from(brokers::Column::Id)
                    .to(products::Column::BrokerId)
                    .into(),
            )
            .filter(
                Condition::all()
                    .add(products::Column::Name.eq(product))
                    .add(brokers::Column::Name.eq(broker))
                    .add(products::Column::Stored.eq(true)),
            )
            .one(self.dbt(tenant_id))
            .await?;

        let enabled = res.is_some();
        Ok(enabled)
    }
    pub async fn validate_broker_candlesticks_limit(
        &self,
        tenant_id: i64,
        broker: &String,
        user_id: &Option<String>,
        from: i64,
    ) -> Result<(), DbErr> {
        if user_id.is_none() {
            let cached_limit = self
                .cache_broker_candlesticks_limit
                .read()
                .unwrap()
                .get(broker);
            match cached_limit {
                Some(Some(limit)) => {
                    if from < Utc::now().timestamp() - limit as i64 * 24 * 60 * 60 {
                        Err(DbErr::Query(RuntimeErr::Internal(format!(
                            "Broker {broker} is limited to access data",
                        ))))
                    } else {
                        Ok(())
                    }
                }
                Some(None) => Ok(()),
                None => {
                    let limit = BrokerLimitation::find()
                        .select_only()
                        .column(broker_limitation::Column::GuestMaxHistoryDays)
                        .join_rev(
                            JoinType::InnerJoin,
                            brokers::Entity::belongs_to(BrokerLimitation)
                                .from(brokers::Column::Id)
                                .to(broker_limitation::Column::BrokerId)
                                .into(),
                        )
                        .filter(brokers::Column::Name.eq(broker))
                        .into_tuple::<i32>()
                        .one(self.dbt(tenant_id))
                        .await?;

                    self.cache_broker_candlesticks_limit
                        .write()
                        .unwrap()
                        .put(broker.to_string(), limit);

                    if let Some(limit) = limit {
                        if from < Utc::now().timestamp() - limit as i64 * 24 * 60 * 60 {
                            Err(DbErr::Query(RuntimeErr::Internal(format!(
                                "Broker {broker} is limited to access data",
                            ))))
                        } else {
                            Ok(())
                        }
                    } else {
                        Ok(())
                    }
                }
            }
        } else {
            Ok(())
        }
    }
    pub async fn validate_symbol_listing_limit(
        &self,
        tenant_id: i64,
        symbol: &String,
        user_id: &Option<String>,
    ) -> Result<(), DbErr> {
        // @TODO: cache
        if user_id.is_none()
            && let Some(limit) = BrokerLimitation::find()
                .select_only()
                .column(broker_limitation::Column::GuestInvisible)
                .join_rev(
                    JoinType::InnerJoin,
                    symbols::Entity::belongs_to(BrokerLimitation)
                        .from(symbols::Column::BrokerId)
                        .to(broker_limitation::Column::BrokerId)
                        .into(),
                )
                .filter(symbols::Column::Symbol.eq(symbol))
                .into_tuple::<bool>()
                .one(self.dbt(tenant_id))
                .await?
            && limit
        {
            Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Symbol {symbol} is limited to see",
            ))))
        } else {
            Ok(())
        }
    }
    pub async fn validate_broker_listing_limit(
        &self,
        tenant_id: i64,
        broker: &String,
        user_id: &Option<String>,
    ) -> Result<(), DbErr> {
        if user_id.is_none()
            && let Some(limit) = BrokerLimitation::find()
                .select_only()
                .column(broker_limitation::Column::GuestInvisible)
                .join_rev(
                    JoinType::InnerJoin,
                    brokers::Entity::belongs_to(BrokerLimitation)
                        .from(brokers::Column::Id)
                        .to(broker_limitation::Column::BrokerId)
                        .into(),
                )
                .filter(brokers::Column::Name.eq(broker))
                .into_tuple::<bool>()
                .one(self.dbt(tenant_id))
                .await?
            && limit
        {
            Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Broker {broker} is limited to see",
            ))))
        } else {
            Ok(())
        }
    }
    pub async fn list_history_price_of_symbols(
        &self,
        tenant_id: i64,
        broker: &str,
        filter: Filter,
    ) -> Result<HashMap<i32, HashMap<i32, Vec<Price>>>, DbErr> {
        let symbol_ids = symbols::Entity::find()
            .select_only()
            .column(symbols::Column::Id)
            .join_rev(
                JoinType::InnerJoin,
                product_anchors::Entity::belongs_to(symbols::Entity)
                    .from(product_anchors::Column::Symbol)
                    .to(symbols::Column::Id)
                    .into(),
            )
            .join_rev(
                JoinType::InnerJoin,
                brokers::Entity::belongs_to(symbols::Entity)
                    .from(brokers::Column::Id)
                    .to(symbols::Column::BrokerId)
                    .into(),
            )
            .filter(product_anchors::Column::Scope.is_in(filter.scopes.clone()))
            .filter(brokers::Column::Name.eq(broker))
            .filter(symbols::Column::Id.gt(filter.after))
            .order_by_asc(symbols::Column::Id)
            .limit(filter.limit)
            .into_tuple::<i32>()
            .all(self.dbt(tenant_id))
            .await?;

        if symbol_ids.is_empty() {
            eprintln!(
                "Not found symbol_id (broker={broker}, scopes={:?})",
                filter.scopes
            );
            return Ok(HashMap::new());
        }

        let from_dt = chrono::DateTime::from_timestamp(filter.from, 0).unwrap_or_default();
        let to_dt = chrono::DateTime::from_timestamp(filter.to, 0).unwrap_or_default();

        let raw_history = price_history::Entity::find()
            .select_only()
            .column(symbols::Column::Id)
            .column(mapping_product_in_store_to_symbol::Column::Id)
            .column(price_history::Column::Buy)
            .column(price_history::Column::Sell)
            .column(price_history::Column::CreatedAt)
            .join_rev(
                JoinType::InnerJoin,
                mapping_product_in_store_to_symbol::Entity::belongs_to(price_history::Entity)
                    .from(mapping_product_in_store_to_symbol::Column::Id)
                    .to(price_history::Column::SymbolId)
                    .into(),
            )
            .join_rev(
                JoinType::InnerJoin,
                product_anchors::Entity::belongs_to(mapping_product_in_store_to_symbol::Entity)
                    .from(product_anchors::Column::Id)
                    .to(mapping_product_in_store_to_symbol::Column::Id)
                    .into(),
            )
            .join_rev(
                JoinType::InnerJoin,
                symbols::Entity::belongs_to(product_anchors::Entity)
                    .from(symbols::Column::Id)
                    .to(product_anchors::Column::Symbol)
                    .into(),
            )
            .filter(symbols::Column::Id.is_in(symbol_ids.clone()))
            .filter(product_anchors::Column::Scope.is_in(filter.scopes))
            .filter(price_history::Column::UpdatedAt.between(from_dt, to_dt))
            .order_by_asc(symbols::Column::Id)
            .order_by_asc(mapping_product_in_store_to_symbol::Column::Id)
            .order_by_asc(price_history::Column::UpdatedAt)
            .into_tuple::<(i32, i32, f32, f32, chrono::DateTime<chrono::Utc>)>()
            .all(self.dbt(tenant_id))
            .await?;

        let mut result_map = HashMap::<i32, HashMap<i32, Vec<Price>>>::new();
        let mut bucket_tracker = HashMap::<(i32, i32, i64), usize>::new();
        let interval_sec = filter.interval as i64;

        for (symbol_id, product_id, buy, sell, created_at) in raw_history {
            let timestamp = created_at.timestamp() + TZ_OFFSET_SEC;
            let bucket = timestamp / interval_sec;
            let tracker_key = (symbol_id, product_id, bucket);
            let symbol_entry = result_map.entry(symbol_id).or_default();
            let prices = symbol_entry.entry(product_id).or_default();

            if let Some(&index) = bucket_tracker.get(&tracker_key) {
                prices[index] = Price {
                    buy,
                    sell,
                    ..Default::default()
                };
            } else {
                prices.push(Price {
                    buy,
                    sell,
                    ..Default::default()
                });
                bucket_tracker.insert(tracker_key, prices.len() - 1);
            }
        }

        Ok(result_map)
    }
    pub async fn list_current_price_of_symbols(
        &self,
        tenant_id: i64,
        broker: &str,
        filter: Filter,
    ) -> Result<HashMap<i32, HashMap<i32, Price>>, DbErr> {
        let symbol_ids = Symbols::find()
            .select_only()
            .column(symbols::Column::Id)
            .join_rev(
                JoinType::InnerJoin,
                product_anchors::Entity::belongs_to(symbols::Entity)
                    .from(product_anchors::Column::Symbol)
                    .to(symbols::Column::Id)
                    .into(),
            )
            .join_rev(
                JoinType::InnerJoin,
                Brokers::belongs_to(Symbols)
                    .from(brokers::Column::Id)
                    .to(symbols::Column::BrokerId)
                    .into(),
            )
            .filter(product_anchors::Column::Scope.is_in(filter.scopes.clone()))
            .filter(brokers::Column::Name.eq(broker))
            .filter(symbols::Column::Id.gt(filter.after))
            .order_by_asc(symbols::Column::Id)
            .limit(filter.limit)
            .into_tuple::<i32>()
            .all(self.dbt(tenant_id))
            .await?;

        if symbol_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let raw_data = Symbols::find()
            .select_only()
            .column(symbols::Column::Id)
            .column(mapping_product_in_store_to_symbol::Column::Id)
            .column(price_current::Column::Buy)
            .column(price_current::Column::Sell)
            .join_rev(
                JoinType::InnerJoin,
                ProductAnchors::belongs_to(Symbols)
                    .from(product_anchors::Column::Symbol)
                    .to(symbols::Column::Id)
                    .into(),
            )
            .join_rev(
                JoinType::InnerJoin,
                MappingProductInStoreToSymbol::belongs_to(ProductAnchors)
                    .from(mapping_product_in_store_to_symbol::Column::Id)
                    .to(product_anchors::Column::Id)
                    .into(),
            )
            .join_rev(
                JoinType::InnerJoin,
                PriceCurrent::belongs_to(MappingProductInStoreToSymbol)
                    .from(price_current::Column::Id)
                    .to(mapping_product_in_store_to_symbol::Column::Id)
                    .into(),
            )
            .filter(symbols::Column::Id.is_in(symbol_ids))
            .filter(product_anchors::Column::Scope.is_in(filter.scopes.clone()))
            .into_tuple::<(i32, i32, Option<f32>, Option<f32>)>()
            .all(self.dbt(tenant_id))
            .await?;

        let mut result_map = HashMap::<i32, HashMap<i32, Price>>::new();

        for (s_id, p_id, buy, sell) in raw_data {
            let price = Price {
                buy: buy.unwrap_or(0.0),
                sell: sell.unwrap_or(0.0),
                ..Default::default()
            };

            result_map.entry(s_id).or_default().insert(p_id, price);
        }

        Ok(result_map)
    }
    pub async fn list_current_price_of_store(
        &self,
        tenant_id: i64,
        store_id: i32,
    ) -> Result<HashMap<String, Price>, DbErr> {
        Ok(PriceCurrent::find()
            .select_only()
            .column(mapping_product_in_store_to_symbol::Column::ProductName)
            .column(price_current::Column::Buy)
            .column(price_current::Column::Sell)
            .join_rev(
                JoinType::InnerJoin,
                MappingProductInStoreToSymbol::belongs_to(PriceCurrent)
                    .from(mapping_product_in_store_to_symbol::Column::Id)
                    .to(price_current::Column::Id)
                    .into(),
            )
            .filter(mapping_product_in_store_to_symbol::Column::Store.eq(store_id))
            .into_tuple::<(String, f32, f32)>()
            .all(self.dbt(tenant_id))
            .await?
            .into_iter()
            .map(|(product_name, buy_price, sell_price)| {
                (
                    product_name,
                    Price {
                        buy: buy_price,
                        sell: sell_price,
                        ..Default::default()
                    },
                )
            })
            .collect::<HashMap<_, _>>())
    }

    /// Lấy thời điểm cập nhật gần nhất (`MAX(updated_at)`) của mỗi tiệm vàng,
    /// tính từ bảng `ohcl_price_current` được join qua `mapping_product_in_store_to_symbol`.
    pub async fn list_store_last_updated(
        &self,
        tenant_id: i64,
    ) -> Result<HashMap<i32, DateTimeUtc>, DbErr> {
        let rows = PriceCurrent::find()
            .select_only()
            .column(mapping_product_in_store_to_symbol::Column::Store)
            .column_as(
                // Tuple (Entity, Column) để render đủ "table"."column" — nếu không,
                // MAX(updated_at) sẽ ambiguous vì cả price_current lẫn mapping đều có cột này.
                Expr::col((price_current::Entity, price_current::Column::UpdatedAt)).max(),
                "max_updated",
            )
            .join_rev(
                JoinType::InnerJoin,
                MappingProductInStoreToSymbol::belongs_to(PriceCurrent)
                    .from(mapping_product_in_store_to_symbol::Column::Id)
                    .to(price_current::Column::Id)
                    .into(),
            )
            .group_by(mapping_product_in_store_to_symbol::Column::Store)
            .into_tuple::<(i32, Option<DateTimeUtc>)>()
            .all(self.dbt(tenant_id))
            .await?;

        Ok(rows
            .into_iter()
            .filter_map(|(store_id, updated)| updated.map(|u| (store_id, u)))
            .collect())
    }
    pub async fn get_price(
        &self,
        tenant_id: i64,
        symbol_ids: &[i32],
        interval: Option<i32>,
    ) -> Result<HashMap<i32, Price>, DbErr> {
        let db = self.dbt(tenant_id);

        // 1. Lấy giá hiện tại
        let current_results = PriceCurrent::find()
            .select_only()
            .column(price_current::Column::Id)
            .column(price_current::Column::Buy)
            .column(price_current::Column::Sell)
            .filter(price_current::Column::Id.is_in(symbol_ids.to_vec()))
            .into_tuple::<(i32, f32, f32)>()
            .all(db)
            .await?;

        if current_results.is_empty() && !symbol_ids.is_empty() {
            return Err(DbErr::Custom("No products found".to_string()));
        }

        let mut history_map = HashMap::new();

        if let Some(sec) = interval {
            let target_time = chrono::Utc::now() - chrono::Duration::seconds(sec as i64);

            let history_data = price_history::Entity::find()
                .filter(price_history::Column::SymbolId.is_in(symbol_ids.to_vec()))
                .filter(price_history::Column::UpdatedAt.lte(target_time))
                .order_by_desc(price_history::Column::UpdatedAt)
                .all(db)
                .await?;

            for h in history_data {
                history_map.entry(h.symbol_id).or_insert((h.buy, h.sell));
            }
        }

        let price_map = current_results
            .into_iter()
            .map(|(id, buy, sell)| {
                let (old_buy, old_sell) = history_map.get(&id).cloned().unwrap_or((buy, sell));
                (
                    id,
                    Price {
                        diff: if interval.is_some() {
                            Some((buy - old_buy, sell - old_sell))
                        } else {
                            None
                        },
                        buy,
                        sell,
                        ..Default::default()
                    },
                )
            })
            .collect::<HashMap<_, _>>();

        Ok(price_map)
    }
    pub async fn update_price(&self, symbol_id: i32, price: &Price) -> Result<(), DbErr> {
        let price_active = price_current::ActiveModel {
            id: Set(symbol_id),
            buy: Set(price.buy),
            sell: Set(price.sell),
            ..Default::default()
        };

        match PriceCurrent::find_by_id(symbol_id)
            .one(self.dbt(symbol_id.into()))
            .await?
        {
            Some(row) => {
                if row.buy != price.buy || row.sell != price.sell {
                    price_active.update(self.dbt(symbol_id.into())).await?;
                }
            }

            None => {
                price_active.insert(self.dbt(symbol_id.into())).await?;
            }
        }

        let history_row = price_history::ActiveModel {
            symbol_id: Set(symbol_id),
            buy: Set(price.buy),
            sell: Set(price.sell),
            ..Default::default()
        };

        history_row.insert(self.dbt(symbol_id.into())).await?;
        Ok(())
    }
    pub async fn get_price_history(
        &self,
        symbol_id: i32,
        limit: u64,
    ) -> Result<Vec<(f32, f32)>, DbErr> {
        Ok(PriceHistory::find()
            .select_only()
            .column(price_history::Column::Buy)
            .column(price_history::Column::Sell)
            .filter(price_history::Column::SymbolId.eq(symbol_id))
            .order_by_desc(price_history::Column::CreatedAt) // Lấy giá mới nhất lên đầu
            .limit(limit)
            .into_tuple::<(f32, f32)>()
            .all(self.dbt(symbol_id.into()))
            .await?
            .iter()
            .map(|(buy, sell)| (*buy, *sell))
            .collect::<Vec<_>>())
    }

    /// Lịch sử giá của nhiều mã trong khoảng thời gian (dùng để tính giá hôm qua
    /// và sparkline 7 ngày trên trang chủ findaily). Không ghi vào DB.
    pub async fn list_price_history_since(
        &self,
        tenant_id: i64,
        product_ids: &[i32],
        since: DateTimeUtc,
    ) -> Result<HashMap<i32, Vec<(i64, f32, f32)>>, DbErr> {
        if product_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = PriceHistory::find()
            .select_only()
            .column(price_history::Column::SymbolId)
            .column(price_history::Column::CreatedAt)
            .column(price_history::Column::Buy)
            .column(price_history::Column::Sell)
            .filter(price_history::Column::SymbolId.is_in(product_ids.to_vec()))
            .filter(price_history::Column::CreatedAt.gte(since))
            .order_by_asc(price_history::Column::CreatedAt)
            .into_tuple::<(i32, DateTimeUtc, f32, f32)>()
            .all(self.dbt(tenant_id))
            .await?;

        let mut map: HashMap<i32, Vec<(i64, f32, f32)>> = HashMap::new();
        for (symbol_id, created_at, buy, sell) in rows {
            let t = created_at.timestamp();
            map.entry(symbol_id).or_default().push((t, buy, sell));
        }
        Ok(map)
    }
    pub async fn upsert_symbol(
        &self,
        tenant_id: i64,
        broker_id: i32,
        product_id: i32,
        symbol_code: &String,
    ) -> Result<(), DbErr> {
        Symbols::insert(symbols::ActiveModel {
            broker_id: Set(broker_id),
            product_id: Set(product_id),
            symbol: Set(symbol_code.to_string()),
            updated_at: Set(Some(Utc::now())),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::columns([
                symbols::Column::BrokerId,
                symbols::Column::ProductId,
                symbols::Column::Symbol,
            ])
            .update_column(symbols::Column::UpdatedAt)
            .to_owned(),
        )
        .exec_with_returning_many(self.dbt(tenant_id))
        .await?;
        Ok(())
    }
    pub async fn get_symbol_id(
        &self,
        tenant_id: i64,
        broker_id: i32,
        product_id: Option<i32>,
        symbol: &String,
    ) -> Result<i32, DbErr> {
        let mut query = Symbols::find()
            .select_only()
            .column(symbols::Column::Id)
            .filter(symbols::Column::BrokerId.eq(broker_id))
            .filter(symbols::Column::Symbol.eq(symbol.clone()));

        if let Some(product_id) = product_id {
            query = query.filter(symbols::Column::ProductId.eq(product_id));
        }

        match query.into_tuple::<i32>().one(self.dbt(tenant_id)).await? {
            Some(id) => Ok(id),
            None => Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Not found symbol {symbol}",
            )))),
        }
    }
    pub async fn list_symbols_by_broker(
        &self,
        tenant_id: i64,
        broker_id: i32,
    ) -> Result<Vec<String>, DbErr> {
        Symbols::find()
            .select_only()
            .column(symbols::Column::Symbol)
            .filter(symbols::Column::BrokerId.eq(broker_id))
            .into_tuple::<String>()
            .all(self.dbt(tenant_id))
            .await
    }
    pub async fn list_symbols_by_product(
        &self,
        tenant_id: i64,
        broker_id: i32,
        product_id: i32,
    ) -> Result<Vec<String>, DbErr> {
        let res = Symbols::find()
            .select_only()
            .column(symbols::Column::Symbol)
            .filter(symbols::Column::BrokerId.eq(broker_id))
            .filter(symbols::Column::ProductId.eq(product_id))
            .into_tuple::<String>()
            .all(self.dbt(tenant_id))
            .await?;

        Ok(res)
    }
    pub async fn get_product_id_from_website(
        &self,
        tenant_id: i64,
        store: &String,
        product: &String,
    ) -> Result<i32, DbErr> {
        // @TODO: product has been identified by scope, we will use it to
        //        distribute pricing in map
        match MappingProductInStoreToSymbol::find()
            .select_only()
            .column(mapping_product_in_store_to_symbol::Column::Id)
            .join_rev(
                JoinType::InnerJoin,
                stores::Entity::belongs_to(MappingProductInStoreToSymbol)
                    .from(stores::Column::Id)
                    .to(mapping_product_in_store_to_symbol::Column::Store)
                    .into(),
            )
            .filter(mapping_product_in_store_to_symbol::Column::ProductName.eq(product.clone()))
            .filter(stores::Column::Name.eq(store))
            .into_tuple::<i32>()
            .one(self.dbt(tenant_id))
            .await?
        {
            Some(id) => Ok(id),
            None => Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Not found {product} in {store}",
            )))),
        }
    }
    pub async fn store_product_name_to_symbol(
        &self,
        tenant_id: i64,
        store: &String,
        product: &String,
    ) -> Result<String, DbErr> {
        match MappingProductInStoreToSymbol::find()
            .select_only()
            .filter(stores::Column::Name.eq(store))
            .filter(mapping_product_in_store_to_symbol::Column::ProductName.eq(product))
            .join_rev(
                JoinType::InnerJoin,
                symbols::Entity::belongs_to(MappingProductInStoreToSymbol)
                    .from(symbols::Column::Id)
                    .to(mapping_product_in_store_to_symbol::Column::Symbol)
                    .into(),
            )
            .join_rev(
                JoinType::InnerJoin,
                stores::Entity::belongs_to(MappingProductInStoreToSymbol)
                    .from(stores::Column::Id)
                    .to(mapping_product_in_store_to_symbol::Column::Store)
                    .into(),
            )
            .column(symbols::Column::Symbol)
            .into_tuple::<String>()
            .one(self.dbt(tenant_id))
            .await?
        {
            Some(symbol) => Ok(symbol),
            None => Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Not found {product} of store {store}",
            )))),
        }
    }
    pub async fn list_paginated_stores(
        &self,
        tenant_id: i64,
        after: i32,
        limit: u64,
        detail: bool,
    ) -> Result<Vec<Store>, DbErr> {
        if detail {
            let basic = Stores::find()
                .select_only()
                .column(stores::Column::Id)
                .column(stores::Column::Name)
                .filter(stores::Column::Id.gt(after))
                .order_by_asc(stores::Column::Id)
                .limit(limit)
                .into_tuple::<(i32, String)>()
                .all(self.dbt(tenant_id))
                .await?;

            if basic.is_empty() {
                return Ok(Vec::new());
            }
            let store_ids: Vec<i32> = basic.iter().map(|(id, _)| *id).collect();

            let mut store_map: BTreeMap<i32, Store> = basic
                .into_iter()
                .map(|(id, name)| {
                    (
                        id,
                        Store {
                            id: Some(id),
                            name: Some(name),
                            locations: Some(Vec::new()),
                            products: Some(ListProduct {
                                data: Vec::new(),
                                next_after: None,
                            }),
                            ..Default::default()
                        },
                    )
                })
                .collect();

            // Left-join tương đương: mọi tiệm đều xuất hiện dù chưa có
            // location hay mapping sản phẩm/giá (directory cần đủ 40+ brand).
            let loc_rows = StoreLocations::find()
                .select_only()
                .column(store_locations::Column::Store)
                .column(store_locations::Column::AddressLine)
                .column(store_locations::Column::District)
                .column(store_locations::Column::Province)
                .column(store_locations::Column::Latitude)
                .column(store_locations::Column::Longitude)
                .filter(store_locations::Column::Store.is_in(store_ids.clone()))
                .order_by_asc(store_locations::Column::Store)
                .into_tuple::<(i32, String, String, String, f32, f32)>()
                .all(self.dbt(tenant_id))
                .await?;

            let mut location_seen = std::collections::HashSet::new();
            for (store_id, address, district, province, latitude, longitude) in loc_rows {
                let loc_key = (store_id, district.clone(), province.clone());
                if location_seen.contains(&loc_key) {
                    continue;
                }
                if let Some(entry) = store_map.get_mut(&store_id)
                    && let Some(ref mut locs) = entry.locations
                {
                    locs.push(Location {
                        address: Some(address),
                        district: Some(district),
                        province: Some(province),
                        latitude: Some(latitude),
                        longitude: Some(longitude),
                    });
                }
                location_seen.insert(loc_key);
            }

            let product_rows = MappingProductInStoreToSymbol::find()
                .select_only()
                .column(mapping_product_in_store_to_symbol::Column::Store)
                .column(mapping_product_in_store_to_symbol::Column::Id)
                .column(mapping_product_in_store_to_symbol::Column::ProductName)
                .column(symbols::Column::Symbol)
                .column(price_current::Column::Buy)
                .column(price_current::Column::Sell)
                .column(price_current::Column::UpdatedAt)
                .join_rev(
                    JoinType::LeftJoin,
                    Symbols::belongs_to(MappingProductInStoreToSymbol)
                        .from(symbols::Column::Id)
                        .to(mapping_product_in_store_to_symbol::Column::Symbol)
                        .into(),
                )
                .join_rev(
                    JoinType::LeftJoin,
                    PriceCurrent::belongs_to(MappingProductInStoreToSymbol)
                        .from(price_current::Column::Id)
                        .to(mapping_product_in_store_to_symbol::Column::Id)
                        .into(),
                )
                .filter(mapping_product_in_store_to_symbol::Column::Store.is_in(store_ids))
                .order_by_asc(mapping_product_in_store_to_symbol::Column::Store)
                .into_tuple::<(
                    i32,
                    i32,
                    String,
                    Option<String>,
                    Option<f32>,
                    Option<f32>,
                    Option<DateTimeUtc>,
                )>()
                .all(self.dbt(tenant_id))
                .await?;

            let mut product_seen = std::collections::HashSet::new();
            for (store_id, product_id, product_name, symbol, buy, sell, updated_at) in product_rows
            {
                let prod_key = (store_id, product_id);
                if product_seen.contains(&prod_key) {
                    continue;
                }
                if let Some(entry) = store_map.get_mut(&store_id)
                    && let Some(ref mut list_prod) = entry.products
                {
                    list_prod.data.push(Product {
                        id: Some(product_id),
                        name: Some(product_name),
                        symbol,
                        price: Some(Price {
                            buy: buy.unwrap_or(0.0),
                            sell: sell.unwrap_or(0.0),
                            timestamp: updated_at.map(|d| d.timestamp_millis() as u64),
                            ..Default::default()
                        }),
                    });
                }
                product_seen.insert(prod_key);
            }

            Ok(store_map.into_values().collect())
        } else {
            Ok(Stores::find()
                .select_only()
                .column(stores::Column::Id)
                .column(stores::Column::Name)
                .filter(stores::Column::Id.gt(after))
                .limit(limit)
                .into_tuple::<(i32, String)>()
                .all(self.dbt(tenant_id))
                .await?
                .into_iter()
                .map(|(id, name)| Store {
                    id: Some(id),
                    name: Some(name.to_string()),
                    ..Default::default()
                })
                .collect::<Vec<_>>())
        }
    }
    pub async fn create_products(
        &self,
        tenant_id: i64,
        broker_id: i32,
        store: &String,
        products: Vec<Product>,
    ) -> Result<ListProduct, DbErr> {
        let mut active_models = Vec::new();
        let mut symbol_mappings = Vec::new();

        let store = self.get_store_detail(tenant_id, store, 0, 0, false).await?;
        let store_id = store.id.ok_or_else(|| {
            DbErr::Query(RuntimeErr::Internal(
                "`store.id` mustn't be None".to_string(),
            ))
        })?;

        for product in products {
            let symbol = product.symbol.ok_or_else(|| {
                DbErr::Query(RuntimeErr::Internal("`id` mustn't be None".to_string()))
            })?;
            let symbol_id = self
                .get_symbol_id(tenant_id, broker_id, None, &symbol)
                .await?;
            let product_name = product.name.ok_or_else(|| {
                DbErr::Query(RuntimeErr::Internal("`name` mustn't be None".to_string()))
            })?;

            active_models.push(mapping_product_in_store_to_symbol::ActiveModel {
                symbol: Set(Some(symbol_id)),
                store: Set(store_id),
                product_name: Set(product_name.clone()),
                ..Default::default()
            });

            symbol_mappings.push(symbol);
        }

        Ok(ListProduct {
            data: mapping_product_in_store_to_symbol::Entity::insert_many(active_models)
                .exec_with_returning_many(self.dbt(tenant_id))
                .await?
                .into_iter()
                .zip(symbol_mappings)
                .map(|(inserted_model, original_symbol)| Product {
                    id: Some(inserted_model.id),
                    name: Some(inserted_model.product_name),
                    symbol: Some(original_symbol),
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
            next_after: None,
        })
    }
    pub async fn get_store_detail(
        &self,
        tenant_id: i64,
        name: &String,
        after: i32,
        limit: u64,
        detail: bool,
    ) -> Result<Store, DbErr> {
        let rows = StoreLocations::find()
            .select_only()
            .column(stores::Column::Id)
            .column(stores::Column::Name)
            .column(store_locations::Column::AddressLine)
            .column(store_locations::Column::District)
            .column(store_locations::Column::Province)
            .column(store_locations::Column::Latitude)
            .column(store_locations::Column::Longitude)
            .join_rev(
                JoinType::InnerJoin,
                stores::Entity::belongs_to(StoreLocations)
                    .from(stores::Column::Id)
                    .to(store_locations::Column::Store)
                    .into(),
            )
            .filter(stores::Column::Name.eq(name))
            .into_tuple::<(i32, String, String, String, String, f32, f32)>()
            .all(self.dbt(tenant_id))
            .await?;

        if rows.is_empty() {
            return Err(DbErr::Query(RuntimeErr::Internal(format!(
                "Not found store {name}",
            ))));
        }

        let (store_id, store_name, _, _, _, _, _) = rows.first().ok_or_else(|| {
            DbErr::Query(RuntimeErr::Internal(format!("Not found store `{name}`")))
        })?;

        let locations: Vec<Location> = rows
            .iter()
            .map(|(_, _, address, district, province, lat, long)| Location {
                address: Some(address.clone()),
                district: Some(district.clone()),
                province: Some(province.clone()),
                latitude: Some(*lat),
                longitude: Some(*long),
            })
            .collect();

        let products_list = if detail {
            let data = mapping_product_in_store_to_symbol::Entity::find()
                .select_only()
                .column(mapping_product_in_store_to_symbol::Column::Id)
                .column(mapping_product_in_store_to_symbol::Column::ProductName)
                .column(symbols::Column::Symbol)
                .column(price_current::Column::Buy)
                .column(price_current::Column::Sell)
                .column(price_current::Column::UpdatedAt)
                .join_rev(
                    JoinType::LeftJoin,
                    Symbols::belongs_to(MappingProductInStoreToSymbol)
                        .from(symbols::Column::Id)
                        .to(mapping_product_in_store_to_symbol::Column::Symbol)
                        .into(),
                )
                .join_rev(
                    JoinType::LeftJoin,
                    PriceCurrent::belongs_to(MappingProductInStoreToSymbol)
                        .from(price_current::Column::Id)
                        .to(mapping_product_in_store_to_symbol::Column::Id)
                        .into(),
                )
                .filter(mapping_product_in_store_to_symbol::Column::Store.eq(*store_id))
                .filter(mapping_product_in_store_to_symbol::Column::Id.gt(after))
                .limit(limit)
                .into_tuple::<(
                    i32,
                    String,
                    Option<String>,
                    Option<f32>,
                    Option<f32>,
                    Option<DateTimeUtc>,
                )>()
                .all(self.dbt(tenant_id))
                .await?
                .into_iter()
                .map(
                    |(id, product_name, symbol, buy, sell, updated_at)| Product {
                        id: Some(id),
                        name: Some(product_name),
                        symbol,
                        price: Some(Price {
                            buy: buy.unwrap_or(0.0),
                            sell: sell.unwrap_or(0.0),
                            timestamp: updated_at.map(|d| d.timestamp_millis() as u64),
                            ..Default::default()
                        }),
                    },
                )
                .collect::<Vec<Product>>();

            let next_after = if data.len() as u64 == limit {
                data.last().and_then(|p| p.id)
            } else {
                None
            };

            Some(ListProduct { data, next_after })
        } else {
            None
        };

        Ok(Store {
            id: Some(*store_id),
            name: Some(store_name.clone()),
            locations: Some(locations),
            products: products_list,
            ..Default::default()
        })
    }
    pub async fn create_stores(
        &self,
        tenant_id: i64,
        stores_input: Vec<Store>,
    ) -> Result<Vec<Store>, DbErr> {
        let db = self.dbt(tenant_id);

        db.transaction::<_, Vec<Store>, DbErr>(|txn| {
            Box::pin(async move {
                let store_active_models: Vec<stores::ActiveModel> = stores_input
                    .iter()
                    .map(|s| stores::ActiveModel {
                        name: Set(s.name.clone().unwrap_or_default()),
                        ..Default::default()
                    })
                    .collect();

                if store_active_models.is_empty() {
                    return Ok(Vec::new());
                }

                let inserted_stores = stores::Entity::insert_many(store_active_models)
                    .exec_with_returning_many(txn)
                    .await?;

                let mut location_active_models = Vec::new();

                for (input_store, inserted_entity) in
                    stores_input.into_iter().zip(inserted_stores.iter())
                {
                    if let Some(locations) = input_store.locations {
                        for loc in locations {
                            location_active_models.push(store_locations::ActiveModel {
                                store: Set(inserted_entity.id),
                                district: Set(loc.district.unwrap_or_default()),
                                province: Set(loc.province.unwrap_or_default()),
                                latitude: Set(loc.latitude.unwrap_or_default()),
                                longitude: Set(loc.longitude.unwrap_or_default()),
                                ..Default::default()
                            });
                        }
                    }
                }

                let mut all_inserted_locations = Vec::new();
                if !location_active_models.is_empty() {
                    all_inserted_locations =
                        store_locations::Entity::insert_many(location_active_models)
                            .exec_with_returning_many(txn)
                            .await?;
                }

                let mut location_map: HashMap<i32, Vec<Location>> = HashMap::new();
                for l in all_inserted_locations {
                    location_map.entry(l.store).or_default().push(Location {
                        address: Some(l.address_line),
                        district: Some(l.district),
                        province: Some(l.province),
                        latitude: Some(l.latitude),
                        longitude: Some(l.longitude),
                    });
                }

                let result = inserted_stores
                    .into_iter()
                    .map(|s| {
                        let id = s.id;
                        Store {
                            id: Some(id),
                            name: Some(s.name),
                            locations: location_map.remove(&id),
                            ..Default::default()
                        }
                    })
                    .collect();

                Ok(result)
            })
        })
        .await
        .map_err(|e| match e {
            sea_orm::TransactionError::Connection(e) => e,
            sea_orm::TransactionError::Transaction(e) => e,
        })
    }
    pub async fn list_paginated_symbols(
        &self,
        tenant_id: i64,
        broker: &str,
        after: i32,
        limit: u64,
        detail: bool,
        scopes: Option<Vec<i32>>,
    ) -> Result<Vec<Symbol>, DbErr> {
        let mut query = Symbols::find()
            .select_only()
            .join_rev(
                JoinType::InnerJoin,
                Brokers::belongs_to(Symbols)
                    .from(brokers::Column::Id)
                    .to(symbols::Column::BrokerId)
                    .into(),
            )
            .column(symbols::Column::Id)
            .filter(symbols::Column::Id.gt(after))
            .filter(brokers::Column::Name.eq(broker))
            .order_by_asc(symbols::Column::Id)
            .limit(limit);

        if let Some(ref scopes) = scopes {
            query = query
                .join_rev(
                    JoinType::InnerJoin,
                    product_anchors::Entity::belongs_to(symbols::Entity)
                        .from(product_anchors::Column::Symbol)
                        .to(symbols::Column::Id)
                        .into(),
                )
                .filter(product_anchors::Column::Scope.is_in(scopes.clone()));
        }

        let symbol_ids = query.into_tuple::<i32>().all(self.dbt(tenant_id)).await?;

        if symbol_ids.is_empty() {
            return Ok(Vec::new());
        }

        if detail {
            let mut query = Symbols::find()
                .select_only()
                .column(symbols::Column::Id)
                .column(symbols::Column::Name)
                .column(symbols::Column::Symbol)
                .column(product_anchors::Column::Description)
                .column(stores::Column::Id)
                .column(stores::Column::Name)
                .column(price_current::Column::Buy)
                .column(price_current::Column::Sell)
                .join_rev(
                    JoinType::InnerJoin,
                    ProductAnchors::belongs_to(Symbols)
                        .from(product_anchors::Column::Symbol)
                        .to(symbols::Column::Id)
                        .into(),
                )
                .join_rev(
                    JoinType::InnerJoin,
                    MappingProductInStoreToSymbol::belongs_to(ProductAnchors)
                        .from(mapping_product_in_store_to_symbol::Column::Id)
                        .to(product_anchors::Column::Id)
                        .into(),
                )
                .join_rev(
                    JoinType::InnerJoin,
                    Stores::belongs_to(ProductAnchors)
                        .from(stores::Column::Id)
                        .to(product_anchors::Column::Store)
                        .into(),
                )
                .join_rev(
                    JoinType::LeftJoin,
                    PriceCurrent::belongs_to(MappingProductInStoreToSymbol)
                        .from(price_current::Column::Id)
                        .to(mapping_product_in_store_to_symbol::Column::Id)
                        .into(),
                )
                .filter(symbols::Column::Id.is_in(symbol_ids));

            if let Some(ref scopes) = scopes {
                query = query.filter(product_anchors::Column::Scope.is_in(scopes.clone()));
            }

            let rows = query
                .order_by_asc(symbols::Column::Id)
                .into_tuple::<(
                    i32,
                    String,
                    String,
                    Option<String>,
                    i32,
                    String,
                    Option<f32>,
                    Option<f32>,
                )>()
                .all(self.dbt(tenant_id))
                .await?;

            let mut symbol_map = BTreeMap::new();
            for (sym_id, sym_name, sym_code, description, store_id, store_name, buy, sell) in rows {
                let symbol_entry = symbol_map.entry(sym_id).or_insert(Symbol {
                    id: Some(sym_id),
                    name: Some(sym_name),
                    symbol: Some(sym_code),
                    stores: Some(Vec::new()),
                    description,
                });

                if let Some(ref mut stores_list) = symbol_entry.stores {
                    stores_list.push(Store {
                        id: Some(store_id),
                        name: Some(store_name),
                        price: Some(Price {
                            buy: buy.unwrap_or(0.0),
                            sell: sell.unwrap_or(0.0),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }
            }

            Ok(symbol_map.into_values().collect())
        } else {
            Ok(Symbols::find()
                .filter(brokers::Column::Name.eq(broker))
                .filter(symbols::Column::Id.is_in(symbol_ids))
                .join_rev(
                    JoinType::InnerJoin,
                    Brokers::belongs_to(Symbols)
                        .from(brokers::Column::Id)
                        .to(symbols::Column::BrokerId)
                        .into(),
                )
                .order_by_asc(symbols::Column::Id)
                .all(self.dbt(tenant_id))
                .await?
                .into_iter()
                .map(|m| Symbol {
                    id: Some(m.id),
                    name: Some(m.name),
                    symbol: Some(m.symbol),
                    ..Default::default()
                })
                .collect())
        }
    }
    pub async fn list_provinces(&self, tenant_id: i64) -> Result<Vec<String>, DbErr> {
        StoreLocations::find()
            .select_only()
            .column(store_locations::Column::Province)
            .distinct()
            .into_tuple()
            .all(self.dbt(tenant_id))
            .await
    }
    /// Giá đại diện của từng tiệm trong một tỉnh, phân trang theo
    /// `ohcl_stores.id` (mỗi tiệm một dòng). Bản cũ phân trang theo
    /// `ohcl_mapping_product_in_store_to_symbol.id` rồi gộp theo tên tiệm nên
    /// một trang chỉ còn 1 tiệm khi tiệm có nhiều sản phẩm.
    pub async fn list_paginated_store_prices_by_provinces(
        &self,
        tenant_id: i64,
        provinces: &[String],
        scopes: Vec<i32>,
        after: i32,
        limit: u64,
    ) -> Result<PaginatedStorePricesByProvince, DbErr> {
        let mut province_prices_map: HashMap<String, Vec<ProvinceStorePrice>> = HashMap::new();
        let mut next_after: Option<i32> = None;
        for province in provinces {
            // Lấy thêm 1 dòng để biết còn trang sau mà không trả trang rỗng.
            let rows = self
                .list_store_gold_prices_in_province(tenant_id, province, &scopes, after, limit + 1)
                .await?;
            let has_more = rows.len() as u64 > limit;
            let page: Vec<ProvinceStorePrice> = rows.into_iter().take(limit as usize).collect();
            if has_more && let Some(last) = page.last() {
                next_after = Some(next_after.map_or(last.store_id, |cur: i32| cur.max(last.store_id)));
            }
            province_prices_map.insert(province.clone(), page);
        }
        Ok(PaginatedStorePricesByProvince {
            province_prices_map,
            next_after,
        })
    }

    /// Query thô vì cần `ROW_NUMBER()` chọn đúng một sản phẩm chủ lực cho mỗi
    /// tiệm. Thứ tự ưu tiên: có giá → vàng miếng SJC → vàng miếng → nhẫn →
    /// nguyên liệu → vàng 9999 khác → bạc thỏi → trang sức (chỉ dùng khi tiệm
    /// không có sản phẩm nào khác).
    async fn list_store_gold_prices_in_province(
        &self,
        _tenant_id: i64,
        province: &str,
        scopes: &[i32],
        after: i32,
        limit: u64,
    ) -> Result<Vec<ProvinceStorePrice>, DbErr> {
        use sea_orm::{ConnectionTrait, DatabaseBackend, Statement, Value};

        // `scopes` đến từ env đã parse i32 nên nội suy trực tiếp an toàn và
        // tránh phải bind mảng.
        let scope_filter = if scopes.is_empty() {
            String::new()
        } else {
            let list = scopes
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "AND EXISTS (SELECT 1 FROM ohcl_product_anchors a \
                 WHERE a.id = m.id AND a.scope IN ({list}))"
            )
        };
        let sql = format!(
            "WITH ranked AS (\
               SELECT s.id AS store_id, s.name AS store_name, m.product_name, \
                      pc.buy, pc.sell, \
                      ROW_NUMBER() OVER (PARTITION BY s.id ORDER BY \
                        CASE WHEN COALESCE(pc.buy, 0) > 0 OR COALESCE(pc.sell, 0) > 0 \
                             THEN 0 ELSE 1 END, \
                        CASE \
                          WHEN lower(m.product_name) LIKE '%usd%' \
                            OR lower(m.product_name) LIKE '%combo%' \
                            OR lower(m.product_name) LIKE '%set %' THEN 95 \
                          WHEN lower(m.product_name) LIKE '%trang sức%' \
                            OR lower(m.product_name) LIKE '%nữ trang%' \
                            OR lower(m.product_name) LIKE '%mỹ nghệ%' THEN 90 \
                          WHEN lower(m.product_name) LIKE '%bạc%' \
                           AND (lower(m.product_name) LIKE '%thỏi%' \
                            OR lower(m.product_name) LIKE '%miếng%') THEN 80 \
                          WHEN lower(m.product_name) LIKE '%sjc%' \
                           AND lower(m.product_name) NOT LIKE '%phi sjc%' THEN 0 \
                          WHEN lower(m.product_name) LIKE '%miếng%' \
                            OR lower(m.product_name) LIKE '%1 lượng%' THEN 10 \
                          WHEN lower(m.product_name) LIKE '%nhẫn%' THEN 20 \
                          WHEN lower(m.product_name) LIKE '%nguyên liệu%' THEN 30 \
                          WHEN lower(m.product_name) LIKE '%9999%' \
                            OR lower(m.product_name) LIKE '%999.9%' THEN 40 \
                          ELSE 60 \
                        END, \
                        m.id) AS rn \
               FROM ohcl_mapping_product_in_store_to_symbol m \
               JOIN ohcl_stores s ON s.id = m.store \
               JOIN ohcl_store_locations l ON l.store = s.id \
               LEFT JOIN ohcl_price_current pc ON pc.id = m.id \
               WHERE l.province = $1 \
                 AND (m.location IS NULL OR m.location = l.id) \
                 AND s.id > $2 \
                 {scope_filter} \
             ) \
             SELECT store_id, store_name, product_name, buy, sell \
             FROM ranked \
             WHERE rn = 1 AND (COALESCE(buy, 0) > 0 OR COALESCE(sell, 0) > 0) \
             ORDER BY store_id \
             LIMIT $3"
        );
        let rows = self
            .db
            .query_all(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                sql,
                vec![
                    Value::String(Some(Box::new(province.to_string()))),
                    Value::Int(Some(after)),
                    Value::BigInt(Some(limit as i64)),
                ],
            ))
            .await?;
        rows.iter()
            .map(|row| {
                let buy: Option<f32> = row.try_get("", "buy")?;
                let sell: Option<f32> = row.try_get("", "sell")?;
                Ok(ProvinceStorePrice {
                    store_id: row.try_get("", "store_id")?,
                    store: row.try_get("", "store_name")?,
                    product: row.try_get("", "product_name")?,
                    buy: buy.unwrap_or(0.0),
                    sell: sell.unwrap_or(0.0),
                })
            })
            .collect()
    }
}

// ─── Bank interest rates (bản gốc đi qua generic table-query ở nginx) ───────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankRateRow {
    pub bank: String,
    pub channel: i32,
    pub rate_1: Option<f32>,
    pub rate_3: Option<f32>,
    pub rate_6: Option<f32>,
    pub rate_9: Option<f32>,
    pub rate_12: Option<f32>,
}

impl Investing {
    /// Lãi suất ngân hàng theo kênh (0=online, 1=tại quầy), cao nhất trước.
    pub async fn list_bank_rates(
        &self,
        channel: i32,
        limit: u64,
    ) -> Result<Vec<BankRateRow>, DbErr> {
        use sea_orm::{ConnectionTrait, DatabaseBackend, QueryResult, Statement};
        let rows: Vec<QueryResult> = self
            .db
            .query_all(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT bank, channel, rate_1, rate_3, rate_6, rate_9, rate_12 \
                 FROM ohcl_bank_interest_rate WHERE channel = $1 \
                 ORDER BY rate_12 DESC NULLS LAST LIMIT $2"
                    .to_string(),
                vec![
                    sea_orm::Value::Int(Some(channel)),
                    sea_orm::Value::BigInt(Some(limit as i64)),
                ],
            ))
            .await?;
        rows.iter()
            .map(|r| {
                Ok(BankRateRow {
                    bank: r.try_get("", "bank")?,
                    channel: r.try_get("", "channel")?,
                    rate_1: r.try_get("", "rate_1")?,
                    rate_3: r.try_get("", "rate_3")?,
                    rate_6: r.try_get("", "rate_6")?,
                    rate_9: r.try_get("", "rate_9")?,
                    rate_12: r.try_get("", "rate_12")?,
                })
            })
            .collect()
    }
}
