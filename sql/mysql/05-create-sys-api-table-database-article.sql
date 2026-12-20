-- Bảng sys_*: API/table registry + article map, port từ algorithm/sql (trừ streams/sinks).
-- Logic: crates/features/dynapi + crates/features/dyntables + crates/features/admin/src/content.rs
-- (xem bản Postgres để biết ngữ nghĩa cột).

CREATE TABLE IF NOT EXISTS `sys_api_map` (
  `id` BIGINT PRIMARY KEY AUTO_INCREMENT,
  `tenant_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `mode` INTEGER NOT NULL DEFAULT 0 COMMENT 'ApiType: 0 Unknown, 1 Create, 2 Delete, 3 Update, 4 Read',
  `name` VARCHAR(200) NOT NULL,
  `url` VARCHAR(1000) NOT NULL,
  `parser` JSON NOT NULL COMMENT 'Vec<Operator> (jq.rs), vd [{"Match":"Data"},"Iter"]',
  `ttl` INTEGER DEFAULT NULL,
  UNIQUE KEY `uk_sys_api_map_tenant_name_mode` (`tenant_id`, `name`, `mode`),
  CONSTRAINT `fk_sys_api_map_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_table_map` (
  `id` BIGINT PRIMARY KEY AUTO_INCREMENT,
  `tenant_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `backend` INTEGER NOT NULL DEFAULT 0 COMMENT 'BackendType: 0 Unknown, 1 Rdbms, 2 Duckdb',
  `name` VARCHAR(200) NOT NULL,
  `schema` JSON NOT NULL COMMENT '{"columns":[{"name":...,"kind":"i64"}]}',
  UNIQUE KEY `uk_sys_table_map_tenant_name` (`tenant_id`, `name`),
  CONSTRAINT `fk_sys_table_map_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_database_map` (
  `id` BIGINT PRIMARY KEY AUTO_INCREMENT,
  `tenant_id` BIGINT NOT NULL,
  `table_id` BIGINT DEFAULT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `token` VARCHAR(200) NOT NULL COMMENT 'Tên service trong sys_token_map chứa DSN đã seal',
  UNIQUE KEY `uk_sys_database_map_tenant_table` (`tenant_id`, `table_id`),
  CONSTRAINT `fk_sys_database_map_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_sys_database_map_table` FOREIGN KEY (`table_id`) REFERENCES `sys_table_map`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_articlemap` (
  `id` BIGINT PRIMARY KEY AUTO_INCREMENT,
  `tenant_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `name` VARCHAR(512) NOT NULL DEFAULT '',
  `loc` VARCHAR(500) NOT NULL,
  `title` TEXT NOT NULL,
  `language` VARCHAR(100) NOT NULL DEFAULT '',
  `keywords` TEXT,
  UNIQUE KEY `uk_sys_articlemap_tenant_loc` (`tenant_id`, `loc`),
  CONSTRAINT `fk_sys_articlemap_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);
