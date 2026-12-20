-- Indexes for sys_* tables to speed up common lookups.
-- PostgreSQL only; MySQL uses inline PRIMARY KEY / UNIQUE constraints instead.

CREATE INDEX IF NOT EXISTS idx_sys_user_tenant_id      ON sys_user(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_token_map_tenant_id ON sys_token_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_oidc_tenant_id      ON sys_oidc(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_host_slug_slug      ON sys_host_slug(slug);
CREATE INDEX IF NOT EXISTS idx_sys_role_tenant         ON sys_role(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_role_map_tenant     ON sys_role_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_sitemap_hidden      ON sys_sitemap(tenant_id, hidden);
CREATE INDEX IF NOT EXISTS idx_sys_filemap_tenant      ON sys_filemap(tenant_id);
CREATE INDEX IF NOT EXISTS idx_cat_doc_price           ON sys_catalog_doc(version_id, price_value);
CREATE INDEX IF NOT EXISTS idx_cat_doc_product         ON sys_catalog_doc(product_id);
CREATE INDEX IF NOT EXISTS idx_cat_ver_tenant          ON sys_catalog_version(tenant_id, active);
CREATE INDEX IF NOT EXISTS idx_cat_ver_product         ON sys_catalog_doc(version_id, product_id);
CREATE INDEX IF NOT EXISTS idx_sys_api_map_tenant      ON sys_api_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_table_map_tenant    ON sys_table_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_database_map_tenant ON sys_database_map(tenant_id);
CREATE INDEX IF NOT EXISTS idx_sys_articlemap_tenant   ON sys_articlemap(tenant_id);