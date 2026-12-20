use crate::error::{Result, TenantError};

/// Reserved slugs that cannot be used by tenants
pub const RESERVED_SLUGS: &[&str] = &["admin", "webhook", "healthz", "metrics", "s", "img", "api"];

/// Normalize host: lowercase, strip port, strip trailing dot
pub fn normalize_host(input: &str) -> String {
    let mut host = input.trim().to_lowercase();

    // Strip trailing dot first
    host = host.trim_end_matches('.').to_string();

    // Strip port (everything after last :)
    if let Some(colon_pos) = host.rfind(':') {
        // Only strip if it looks like a port (digits after colon)
        let after_colon = &host[colon_pos + 1..];
        if after_colon.chars().all(|c| c.is_ascii_digit()) {
            host = host[..colon_pos].to_string();
        }
    }

    host
}

/// Validate slug format
pub fn validate_slug(slug: &str) -> Result<()> {
    if slug.is_empty() {
        return Err(TenantError::InvalidSlug(slug.to_string()));
    }
    if slug.len() > 63 {
        return Err(TenantError::InvalidSlug(format!("{} (too long)", slug)));
    }
    if !slug
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(TenantError::InvalidSlug(slug.to_string()));
    }
    if slug.starts_with('-') || slug.ends_with('-') {
        return Err(TenantError::InvalidSlug(slug.to_string()));
    }
    if RESERVED_SLUGS.contains(&slug) {
        return Err(TenantError::ReservedSlug(slug.to_string()));
    }
    Ok(())
}

/// Validate host format (after normalization)
pub fn validate_host(host: &str) -> Result<()> {
    let normalized = normalize_host(host);
    if normalized != host {
        return Err(TenantError::InvalidHost(format!(
            "host '{}' normalizes to '{}'",
            host, normalized
        )));
    }
    if normalized.is_empty() {
        return Err(TenantError::InvalidHost(host.to_string()));
    }
    Ok(())
}

/// Validate path prefix (must start and end with /)
pub fn validate_path_prefix(prefix: &str) -> Result<()> {
    if !prefix.starts_with('/') || !prefix.ends_with('/') {
        return Err(TenantError::InvalidPathPrefix(prefix.to_string()));
    }
    if prefix.len() < 2 {
        return Err(TenantError::InvalidPathPrefix(prefix.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_host() {
        assert_eq!(normalize_host("Example.VN:443."), "example.vn");
        assert_eq!(normalize_host("localhost:4321"), "localhost");
        assert_eq!(normalize_host("127.0.0.1"), "127.0.0.1");
        assert_eq!(normalize_host("Example.COM"), "example.com");
        assert_eq!(normalize_host("test."), "test");
    }

    #[test]
    fn test_validate_slug() {
        assert!(validate_slug("example").is_ok());
        assert!(validate_slug("pet-verse-123").is_ok());
        assert!(validate_slug("Petverse").is_err()); // uppercase
        assert!(validate_slug("pet_verse").is_err()); // underscore
        assert!(validate_slug("admin").is_err()); // reserved
        assert!(validate_slug("").is_err());
        assert!(validate_slug(&"a".repeat(64)).is_err()); // too long
    }

    #[test]
    fn test_validate_host() {
        assert!(validate_host("example.vn").is_ok());
        assert!(validate_host("localhost").is_ok());
        assert!(validate_host("Petverse.VN").is_err()); // not normalized
        assert!(validate_host("example.vn:443").is_err()); // not normalized
    }

    #[test]
    fn test_validate_path_prefix() {
        assert!(validate_path_prefix("/products/").is_ok());
        assert!(validate_path_prefix("/").is_err()); // too short
        assert!(validate_path_prefix("products/").is_err()); // missing leading /
        assert!(validate_path_prefix("/products").is_err()); // missing trailing /
    }
}
