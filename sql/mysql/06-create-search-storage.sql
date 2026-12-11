-- Catalog search storage (MySQL version) — see docs/09-search-architecture.md §7.
-- MySQL parity for sql/postgres/06-create-search-storage.sql.
-- Notes: JSONB → JSON; the (tenant_id, active) unique key works because MySQL
-- allows multiple NULLs in a unique index, same as Postgres.

-- 3.12 sys_catalog_version
CREATE TABLE IF NOT EXISTS `sys_catalog_version` (
    `id`            BIGINT PRIMARY KEY AUTO_INCREMENT,
    `tenant_id`     BIGINT NOT NULL,
    `data_version`  VARCHAR(64) NOT NULL,          -- "<unix_ms>-<sha8>" (docs/08 §4.3)
    `generated_at`  TIMESTAMP NOT NULL,
    `doc_count`     INT NOT NULL,
    `avg_doc_len`   DOUBLE NOT NULL,
    `index_format`  SMALLINT NOT NULL,
    `active`        SMALLINT DEFAULT NULL,         -- 1 = active; NULL = superseded
    `created_at`    TIMESTAMP DEFAULT CURRENT_TIMESTAMP,

    UNIQUE KEY `uk_cat_ver_tenant_data` (`tenant_id`, `data_version`),
    UNIQUE KEY `uk_cat_ver_tenant_active` (`tenant_id`, `active`),
    CONSTRAINT `ck_cat_ver_active` CHECK (`active` IS NULL OR `active` = 1)
);

-- 3.13 sys_catalog_doc
CREATE TABLE IF NOT EXISTS `sys_catalog_doc` (
    `version_id`  BIGINT NOT NULL,
    `doc_idx`     INT NOT NULL,
    `product_id`  VARCHAR(64) NOT NULL,
    `price_value` DECIMAL(12,2) DEFAULT NULL,
    `payload`     JSON NOT NULL,                   -- catalog::Product
    `search_text` TEXT NOT NULL,                   -- already normalized (rebuild input)

    PRIMARY KEY (`version_id`, `doc_idx`),
    UNIQUE KEY `uk_cat_doc_product` (`version_id`, `product_id`),
    CONSTRAINT `fk_cat_doc_version` FOREIGN KEY (`version_id`)
        REFERENCES `sys_catalog_version`(`id`) ON DELETE CASCADE
);

-- 3.14 sys_search_term
CREATE TABLE IF NOT EXISTS `sys_search_term` (
    `version_id` BIGINT NOT NULL,
    `term`       VARCHAR(64) NOT NULL,
    `df`         INT NOT NULL,
    `postings`   JSON NOT NULL,                   -- [[doc_idx, field_mask, tf], ...]

    PRIMARY KEY (`version_id`, `term`),
    CONSTRAINT `fk_cat_term_version` FOREIGN KEY (`version_id`)
        REFERENCES `sys_catalog_version`(`id`) ON DELETE CASCADE
);

-- No updated_at trigger needed: rows are insert-once per version (never updated
-- in place), except the active flag flip on sys_catalog_version.
