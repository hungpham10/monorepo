//! Port rút gọn của `integration::QueryCandleSticks`: bảng profile
//! broker→(URL template, 6 JsonQuery) giữ nguyên, nhưng bỏ weekly-block
//! cache (LruCache theo tuần) — fetch thẳng broker mỗi request. Biz:
//! URL chứa `{provider}` khi profile là alias (findaily), `{stock}/{res}/
//! {from}/{to}/{limit}` điền theo tham số. `CANDLESTICK_MAPPING` (JSON env)
//! map tên profile → provider thật, như bản gốc.

use std::collections::HashMap;
use std::io::{Error, ErrorKind};

use jq::JsonQuery;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct CandleStick {
    /// Unix timestamp (seconds).
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

trait JsonValueExt {
    fn as_f64_lossy(&self) -> f64;
    fn as_i64_lossy(&self) -> i64;
}

impl JsonValueExt for Value {
    fn as_f64_lossy(&self) -> f64 {
        match self {
            Value::Number(n) => n.as_f64().unwrap_or(0.0),
            Value::String(s) => s.parse::<f64>().unwrap_or(0.0),
            _ => 0.0,
        }
    }
    fn as_i64_lossy(&self) -> i64 {
        match self {
            Value::Number(n) => n.as_i64().unwrap_or(0),
            Value::String(s) => s.parse::<i64>().unwrap_or(0),
            _ => 0,
        }
    }
}

struct Profile {
    url_template: String,
    queries: [JsonQuery; 6],
}

/// (name, url_template, [t, o, h, l, c, v] paths) — copy nguyên từ
/// `integration/src/ohcl.rs` của algorithm.
const RAW_PROFILES: &[(&str, &str, [&str; 6])] = &[
    (
        "ssi",
        "https://iboard-api.ssi.com.vn/statistics/charts/history?from={from}&to={to}&symbol={stock}&resolution={res}",
        [
            "data.t[]", "data.o[]", "data.h[]", "data.l[]", "data.c[]", "data.v[]",
        ],
    ),
    (
        "vix",
        " https://xpower.vixs.vn/tvchart/history?resolution={res}&symbol={stock}&from={from}&to={to}",
        [
            "d[].time",
            "d[].open",
            "d[].high",
            "d[].low",
            "d[].close",
            "d[].volume",
        ],
    ),
    (
        "dnse",
        "https://api.dnse.com.vn/chart-api/v2/ohlcs/{kind}?from={from}&to={to}&symbol={stock}&resolution={res}",
        ["t[]", "o[]", "h[]", "l[]", "c[]", "v[]"],
    ),
    (
        "dragon",
        "https://godragon.vdsc.com.vn/IdragonMarketDataServer/trading-view/rest/history?symbol={stock}&resolution={res}&from={from}&to={to}&countback={limit}",
        ["t[]", "o[]", "h[]", "l[]", "c[]", "v[]"],
    ),
    (
        "binance",
        "https://api.binance.com/api/v3/klines?startTime={from}&endTime={to}&symbol={stock}&interval={res}&limit={limit}",
        ["[].0", "[].1", "[].2", "[].3", "[].4", "[].5"],
    ),
    (
        "msn",
        "https://assets.msn.com/service/MSNFinance/Quotes/Chart?apikey=0Q_697_8_Z_S_1_1&ocid=finance-utils-peregrine&symbol={stock}&interval={res}&period={limit}",
        [
            "series.dataPoints[].0",
            "series.dataPoints[].1",
            "series.dataPoints[].2",
            "series.dataPoints[].3",
            "series.dataPoints[].4",
            "series.dataPoints[].5",
        ],
    ),
    (
        "yahoo",
        "https://query1.finance.yahoo.com/v8/finance/chart/{stock}?interval={res}&period1={from}&period2={to}",
        [
            "chart.result.timestamp[]",
            "chart.result.indicators.quote.open[]",
            "chart.result.indicators.quote.low[]",
            "chart.result.indicators.quote.high[]",
            "chart.result.indicators.quote.close[]",
            "chart.result.indicators.quote.volume[]",
        ],
    ),
    (
        "simplefx",
        "https://candles.simplefx.com/api/v3/candles?symbol={stock}&cPeriod={res}&timeFrom={from}&timeTo={to}",
        [
            "data[].time",
            "data[].open",
            "data[].high",
            "data[].low",
            "data[].close",
            "data[].size",
        ],
    ),
    (
        "findaily",
        "https://findaily.vn/api/investing/v1/ohcl/candles/{provider}/{stock}?resolution={res}&from={from}&to={to}&limit={limit}",
        [
            "ohcl[].t", "ohcl[].o", "ohcl[].h", "ohcl[].l", "ohcl[].c", "ohcl[].v",
        ],
    ),
];

/// SimpleFX candles endpoint takes `cPeriod` in seconds (not `1H`/`1D`).
fn simplefx_period(resolution: &str) -> Result<String, Error> {
    let period = match resolution {
        "1m" => "60",
        "5m" => "300",
        "15m" => "900",
        "30m" => "1800",
        "1H" | "1h" => "3600",
        "4H" | "4h" => "14400",
        "1D" | "1d" => "86400",
        "1W" | "1w" => "604800",
        // Uppercase `1M` is one month in the investing dictionary.
        "1M" => "2592000",
        other if !other.is_empty() && other.chars().all(|c| c.is_ascii_digit()) => other,
        other => {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("Unsupported SimpleFX resolution '{other}'"),
            ));
        }
    };
    Ok(period.to_string())
}

pub struct QueryCandleSticks {
    client: reqwest::Client,
    profiles: HashMap<String, Profile>,
    mapping: HashMap<String, String>,
}

impl QueryCandleSticks {
    pub fn new(client: reqwest::Client) -> Result<Self, Error> {
        let mut profiles = HashMap::new();
        for (name, url, paths) in RAW_PROFILES {
            let queries = [
                JsonQuery::parse(paths[0])?,
                JsonQuery::parse(paths[1])?,
                JsonQuery::parse(paths[2])?,
                JsonQuery::parse(paths[3])?,
                JsonQuery::parse(paths[4])?,
                JsonQuery::parse(paths[5])?,
            ];
            profiles.insert(
                name.to_string(),
                Profile {
                    url_template: url.trim().to_string(),
                    queries,
                },
            );
        }
        let mapping: HashMap<String, String> = serde_json::from_str(
            &std::env::var("CANDLESTICK_MAPPING").unwrap_or_else(|_| "{}".into()),
        )
        .unwrap_or_default();
        Ok(Self {
            client,
            profiles,
            mapping,
        })
    }

    pub async fn get_candlesticks(
        &self,
        profile_name: &str,
        stock: &str,
        resolution: &str,
        from: i64,
        to: i64,
        limit: usize,
    ) -> Result<Vec<CandleStick>, Error> {
        self.get_candlesticks_with_url_provider(
            profile_name,
            stock,
            resolution,
            from,
            to,
            limit,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn get_candlesticks_with_url_provider(
        &self,
        profile_name: &str,
        stock: &str,
        resolution: &str,
        from: i64,
        to: i64,
        limit: usize,
        url_provider: Option<&str>,
    ) -> Result<Vec<CandleStick>, Error> {
        if profile_name.is_empty() {
            return Err(Error::new(ErrorKind::InvalidData, "Provider not specified"));
        }
        let profile = self.profiles.get(profile_name).ok_or_else(|| {
            Error::new(
                ErrorKind::NotFound,
                format!("Unknown broker profile '{profile_name}'"),
            )
        })?;
        let provider = url_provider.map(str::to_string).unwrap_or_else(|| {
            self.mapping
                .get(profile_name)
                .cloned()
                .unwrap_or_else(|| profile_name.to_string())
        });

        let broker_resolution = if profile_name == "simplefx" {
            simplefx_period(resolution)?
        } else {
            resolution.to_string()
        };
        let url = profile
            .url_template
            .replace("{provider}", &provider)
            .replace("{kind}", &provider)
            .replace("{stock}", stock)
            .replace("{res}", &broker_resolution)
            .replace("{from}", &from.to_string())
            .replace("{to}", &to.to_string())
            .replace("{limit}", &limit.to_string());

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| Error::other(format!("broker request failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(Error::other(format!("broker HTTP {}", resp.status())));
        }
        let json: Value = resp
            .json()
            .await
            .map_err(|e| Error::other(format!("broker JSON parse failed: {e}")))?;

        let cols: Vec<Vec<Value>> = profile.queries.iter().map(|q| q.execute(&json)).collect();
        let n = cols.iter().map(|c| c.len()).min().unwrap_or(0);
        let mut candles: Vec<CandleStick> = (0..n)
            .map(|i| CandleStick {
                t: cols[0][i].as_i64_lossy(),
                o: cols[1][i].as_f64_lossy(),
                h: cols[2][i].as_f64_lossy(),
                l: cols[3][i].as_f64_lossy(),
                c: cols[4][i].as_f64_lossy(),
                v: cols[5][i].as_f64_lossy(),
            })
            .collect();
        candles.sort_by_key(|c| c.t);
        candles.dedup_by_key(|c| c.t);
        Ok(candles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simplefx_resolution_maps_to_seconds() {
        assert_eq!(simplefx_period("1D").unwrap(), "86400");
        assert_eq!(simplefx_period("1H").unwrap(), "3600");
        assert_eq!(simplefx_period("4H").unwrap(), "14400");
        assert_eq!(simplefx_period("1M").unwrap(), "2592000");
        assert_eq!(simplefx_period("5m").unwrap(), "300");
        assert_eq!(simplefx_period("1m").unwrap(), "60");
        assert_eq!(simplefx_period("1W").unwrap(), "604800");
        assert_eq!(simplefx_period("3600").unwrap(), "3600");
        assert!(simplefx_period("2H").is_err());
    }
}
