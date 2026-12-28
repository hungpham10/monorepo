-- Bảng sys_*: API/table registry + article map, port từ algorithm/sql (trừ streams/sinks).
-- Logic: crates/features/dynapi + crates/features/dyntables + crates/features/admin/src/content.rs
-- (xem bản Postgres để biết ngữ nghĩa cột).
-- sys_api_map executor chung: GET /api/admin/v1/api-map/{id} (tenant từ Host;
-- HTTP -> {"query": ...}, ws://|wss:// -> SSE qua cột `stream`); thêm nguồn mới
-- chỉ cần thêm row, không cần code Rust. Chỉ GET numeric id được mở public qua
-- rule tĩnh trong conf/nginx/map/01-jwt.conf.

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
  `stream` JSON DEFAULT NULL COMMENT 'WebSocket→SSE config: {"send":[...]}',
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

-- Reconcile legacy production registry tables (idempotent via information_schema).
DROP PROCEDURE IF EXISTS lazycat_reconcile_registry;
DELIMITER //
CREATE PROCEDURE lazycat_reconcile_registry()
BEGIN
  DECLARE v_count INT DEFAULT 0;

  -- sys_api_map
  SELECT COUNT(*) INTO v_count FROM `sys_api_map` WHERE `tenant_id` IS NULL OR `name` IS NULL OR `url` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_api_map has rows with NULL tenant_id/name/url';
  END IF;
  UPDATE `sys_api_map` SET `mode` = 0 WHERE `mode` IS NULL;
  UPDATE `sys_api_map` SET `parser` = '[]' WHERE `parser` IS NULL;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_api_map' AND COLUMN_NAME = 'stream'
  ) THEN
    ALTER TABLE `sys_api_map` ADD COLUMN `stream` JSON DEFAULT NULL;
  END IF;
  ALTER TABLE `sys_api_map`
    MODIFY COLUMN `tenant_id` BIGINT NOT NULL,
    MODIFY COLUMN `mode` INTEGER NOT NULL DEFAULT 0,
    MODIFY COLUMN `name` VARCHAR(200) NOT NULL,
    MODIFY COLUMN `url` VARCHAR(1000) NOT NULL,
    MODIFY COLUMN `parser` JSON NOT NULL;
  SELECT COUNT(*) INTO v_count
  FROM `sys_api_map` m LEFT JOIN `sys_tenant` t ON t.`id` = m.`tenant_id`
  WHERE t.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_api_map has rows referencing a missing tenant';
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_api_map'
      AND COLUMN_NAME = 'tenant_id' AND REFERENCED_TABLE_NAME = 'sys_tenant'
  ) THEN
    ALTER TABLE `sys_api_map` ADD CONSTRAINT `fk_sys_api_map_tenant`
      FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE;
  END IF;

  -- sys_table_map
  SELECT COUNT(*) INTO v_count FROM `sys_table_map` WHERE `tenant_id` IS NULL OR `name` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_table_map has rows with NULL tenant_id/name';
  END IF;
  UPDATE `sys_table_map` SET `backend` = 0 WHERE `backend` IS NULL;
  UPDATE `sys_table_map` SET `schema` = '{"columns":[]}' WHERE `schema` IS NULL;
  ALTER TABLE `sys_table_map`
    MODIFY COLUMN `tenant_id` BIGINT NOT NULL,
    MODIFY COLUMN `backend` INTEGER NOT NULL DEFAULT 0,
    MODIFY COLUMN `name` VARCHAR(200) NOT NULL,
    MODIFY COLUMN `schema` JSON NOT NULL;
  SELECT COUNT(*) INTO v_count
  FROM `sys_table_map` m LEFT JOIN `sys_tenant` t ON t.`id` = m.`tenant_id`
  WHERE t.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_table_map has rows referencing a missing tenant';
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_table_map'
      AND COLUMN_NAME = 'tenant_id' AND REFERENCED_TABLE_NAME = 'sys_tenant'
  ) THEN
    ALTER TABLE `sys_table_map` ADD CONSTRAINT `fk_sys_table_map_tenant`
      FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE;
  END IF;

  -- sys_database_map
  SELECT COUNT(*) INTO v_count FROM `sys_database_map` WHERE `tenant_id` IS NULL OR `token` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_database_map has rows with NULL tenant_id/token';
  END IF;
  ALTER TABLE `sys_database_map`
    MODIFY COLUMN `tenant_id` BIGINT NOT NULL,
    MODIFY COLUMN `token` VARCHAR(200) NOT NULL;
  SELECT COUNT(*) INTO v_count
  FROM `sys_database_map` m LEFT JOIN `sys_tenant` t ON t.`id` = m.`tenant_id`
  WHERE t.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_database_map has rows referencing a missing tenant';
  END IF;
  SELECT COUNT(*) INTO v_count
  FROM `sys_database_map` m LEFT JOIN `sys_table_map` tm ON tm.`id` = m.`table_id`
  WHERE m.`table_id` IS NOT NULL AND tm.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_database_map has rows referencing a missing table_id';
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_database_map'
      AND COLUMN_NAME = 'tenant_id' AND REFERENCED_TABLE_NAME = 'sys_tenant'
  ) THEN
    ALTER TABLE `sys_database_map` ADD CONSTRAINT `fk_sys_database_map_tenant`
      FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_database_map'
      AND COLUMN_NAME = 'table_id' AND REFERENCED_TABLE_NAME = 'sys_table_map'
  ) THEN
    ALTER TABLE `sys_database_map` ADD CONSTRAINT `fk_sys_database_map_table`
      FOREIGN KEY (`table_id`) REFERENCES `sys_table_map`(`id`) ON DELETE CASCADE;
  END IF;

  -- sys_articlemap
  SELECT COUNT(*) INTO v_count FROM `sys_articlemap` WHERE `tenant_id` IS NULL OR `loc` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_articlemap has rows with NULL tenant_id/loc';
  END IF;
  UPDATE `sys_articlemap` SET `name` = '' WHERE `name` IS NULL;
  UPDATE `sys_articlemap` SET `title` = '' WHERE `title` IS NULL;
  UPDATE `sys_articlemap` SET `language` = '' WHERE `language` IS NULL;
  DELETE a FROM `sys_articlemap` a
    INNER JOIN `sys_articlemap` b
      ON a.`tenant_id` = b.`tenant_id` AND a.`loc` = b.`loc` AND a.`id` < b.`id`;
  ALTER TABLE `sys_articlemap`
    MODIFY COLUMN `tenant_id` BIGINT NOT NULL,
    MODIFY COLUMN `name` VARCHAR(512) NOT NULL DEFAULT '',
    MODIFY COLUMN `loc` VARCHAR(500) NOT NULL,
    MODIFY COLUMN `title` TEXT NOT NULL,
    MODIFY COLUMN `language` VARCHAR(100) NOT NULL DEFAULT '';
  SELECT COUNT(*) INTO v_count
  FROM `sys_articlemap` m LEFT JOIN `sys_tenant` t ON t.`id` = m.`tenant_id`
  WHERE t.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_articlemap has rows referencing a missing tenant';
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_articlemap'
      AND INDEX_NAME = 'uk_sys_articlemap_tenant_loc'
  ) THEN
    ALTER TABLE `sys_articlemap` ADD UNIQUE KEY `uk_sys_articlemap_tenant_loc` (`tenant_id`, `loc`);
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_articlemap'
      AND COLUMN_NAME = 'tenant_id' AND REFERENCED_TABLE_NAME = 'sys_tenant'
  ) THEN
    ALTER TABLE `sys_articlemap` ADD CONSTRAINT `fk_sys_articlemap_tenant`
      FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE;
  END IF;
END//
DELIMITER ;
CALL lazycat_reconcile_registry();
DROP PROCEDURE lazycat_reconcile_registry;
