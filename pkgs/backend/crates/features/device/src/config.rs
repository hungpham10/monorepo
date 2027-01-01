//! Cấu hình thời hạn/xoay khóa cho device auth (đọc từ env lúc khởi động).

use std::env;

pub const DEFAULT_TTL_SECS: i64 = 30 * 24 * 3600;
pub const DEFAULT_REFRESH_BEFORE_SECS: i64 = 7 * 24 * 3600;
pub const DEFAULT_OVERLAP_SECS: i64 = 24 * 3600;
pub const DEFAULT_MAX_TTL_SECS: i64 = 180 * 24 * 3600;
pub const DEFAULT_PAIR_TTL_SECS: i64 = 600;
pub const DEFAULT_NONCE_WINDOW_SECS: i64 = 300;
pub const DEFAULT_CLOCK_SKEW_SECS: i64 = 300;

#[derive(Clone, Debug)]
pub struct DeviceConfig {
    pub ttl_secs: i64,
    pub refresh_before_secs: i64,
    pub overlap_secs: i64,
    pub expired_grace_secs: i64,
    pub max_ttl_secs: i64,
    pub pair_ttl_secs: i64,
    pub nonce_window_secs: i64,
    pub clock_skew_secs: i64,
    /// `DEVICE_AUTH_ENFORCE` (mặc định **true**): route được bảo vệ từ chối
    /// request không có chữ ký device. Chỉ tắt khi env khai tường minh một
    /// giá trị false (`0/false/no/off`) cho mục đích chuyển đổi/debug.
    pub enforce: bool,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        Self {
            ttl_secs: DEFAULT_TTL_SECS,
            refresh_before_secs: DEFAULT_REFRESH_BEFORE_SECS,
            overlap_secs: DEFAULT_OVERLAP_SECS,
            expired_grace_secs: 0,
            max_ttl_secs: DEFAULT_MAX_TTL_SECS,
            pair_ttl_secs: DEFAULT_PAIR_TTL_SECS,
            nonce_window_secs: DEFAULT_NONCE_WINDOW_SECS,
            clock_skew_secs: DEFAULT_CLOCK_SKEW_SECS,
            enforce: true,
        }
    }
}

impl DeviceConfig {
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Some(v) = env_i64("DEVICE_TTL_SECS") {
            cfg.ttl_secs = v;
        }
        if let Some(v) = env_i64("DEVICE_REFRESH_BEFORE_SECS") {
            cfg.refresh_before_secs = v;
        }
        if let Some(v) = env_i64("DEVICE_OVERLAP_SECS") {
            cfg.overlap_secs = v;
        }
        if let Some(v) = env_i64("DEVICE_EXPIRED_GRACE_SECS") {
            cfg.expired_grace_secs = v;
        }
        if let Some(v) = env_i64("DEVICE_MAX_TTL_SECS") {
            cfg.max_ttl_secs = v;
        }
        if let Some(v) = env_i64("DEVICE_PAIR_TTL_SECS") {
            cfg.pair_ttl_secs = v;
        }
        if let Some(v) = env_i64("DEVICE_NONCE_WINDOW_SECS") {
            cfg.nonce_window_secs = v;
        }
        if let Some(v) = env_i64("DEVICE_CLOCK_SKEW_SECS") {
            cfg.clock_skew_secs = v;
        }
        cfg.enforce = env::var("DEVICE_AUTH_ENFORCE")
            .map(|v| parse_enforce(&v))
            .unwrap_or(true);
        cfg
    }

    /// Giá trị thời hạn hiệu lực của một device: ghi đè theo device nếu có,
    /// nếu không dùng mặc định; luôn bị chặn bởi `max_ttl_secs`.
    pub fn effective_ttl(&self, device_ttl: Option<i64>) -> i64 {
        let ttl = device_ttl.unwrap_or(self.ttl_secs);
        ttl.clamp(1, self.max_ttl_secs.max(1))
    }

    pub fn effective_refresh_before(&self, device_refresh: Option<i64>, ttl: i64) -> i64 {
        let refresh = device_refresh.unwrap_or(self.refresh_before_secs);
        // refresh_at phải nằm trong (now, expires_at): nếu cấu hình refresh
        // >= ttl thì rotate ngay lần kiểm tra kế tiếp.
        if refresh >= ttl { ttl } else { refresh.max(0) }
    }

    pub fn effective_overlap(&self, device_overlap: Option<i64>) -> i64 {
        device_overlap.unwrap_or(self.overlap_secs).max(0)
    }
}

/// Mặc định enforce = true; chỉ các giá trị false tường minh mới tắt.
fn parse_enforce(v: &str) -> bool {
    !matches!(
        v.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "no" | "off"
    )
}

fn env_i64(key: &str) -> Option<i64> {
    env::var(key).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforce_defaults_on_unless_explicitly_disabled() {
        assert!(DeviceConfig::default().enforce);
        assert!(parse_enforce("true"));
        assert!(parse_enforce("1"));
        assert!(parse_enforce(""));
        assert!(!parse_enforce("false"));
        assert!(!parse_enforce("0"));
        assert!(!parse_enforce(" OFF "));
    }

    #[test]
    fn effective_values_respect_max_and_clamp() {
        let cfg = DeviceConfig::default();
        assert_eq!(cfg.effective_ttl(None), DEFAULT_TTL_SECS);
        assert_eq!(
            cfg.effective_ttl(Some(DEFAULT_MAX_TTL_SECS * 2)),
            DEFAULT_MAX_TTL_SECS
        );
        assert_eq!(cfg.effective_refresh_before(Some(10), 5), 5);
        assert_eq!(
            cfg.effective_refresh_before(None, DEFAULT_TTL_SECS),
            DEFAULT_REFRESH_BEFORE_SECS
        );
        assert_eq!(cfg.effective_overlap(Some(-1)), 0);
    }
}
