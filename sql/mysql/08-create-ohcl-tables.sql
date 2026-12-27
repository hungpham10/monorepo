-- Bảng ohcl_*: port từ algorithm/sql/mysql/02 (investing). Logic: crates/features/investing.
-- Production's legacy `ohcl_bank_interest_rate` (id/tenant_id/1_month..12_month)
-- is not migrated anymore: rename it to *_legacy and start with a canonical table.
DROP PROCEDURE IF EXISTS lazycat_prepare_ohcl_legacy;
DELIMITER //
CREATE PROCEDURE lazycat_prepare_ohcl_legacy()
BEGIN
  IF EXISTS (
    SELECT 1 FROM information_schema.TABLES
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_bank_interest_rate'
  ) AND NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_bank_interest_rate'
      AND COLUMN_NAME = 'channel'
  ) THEN
    IF EXISTS (
      SELECT 1 FROM information_schema.TABLES
      WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_bank_interest_rate_legacy'
    ) THEN
      SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'ohcl_bank_interest_rate_legacy already exists; cannot rename legacy table';
    END IF;
    SET @lazycat_ddl = 'RENAME TABLE `ohcl_bank_interest_rate` TO `ohcl_bank_interest_rate_legacy`';
    PREPARE lazycat_stmt FROM @lazycat_ddl;
    EXECUTE lazycat_stmt;
    DEALLOCATE PREPARE lazycat_stmt;
  END IF;
END//
DELIMITER ;
CALL lazycat_prepare_ohcl_legacy();
DROP PROCEDURE lazycat_prepare_ohcl_legacy;

CREATE TABLE IF NOT EXISTS `ohcl_products` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `broker_id` integer,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `name` varchar(500) NOT NULL,
  `enabled` boolean DEFAULT FALSE,
  `stored` boolean NOT NULL DEFAULT FALSE,

  UNIQUE KEY `unique_ohcl_products_name` (`broker_id`, `name`)
);

CREATE TABLE IF NOT EXISTS `ohcl_brokers` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `name` varchar(100) NOT NULL,
  `alias` integer DEFAULT NULL,

  UNIQUE KEY `unique_ohcl_brokers_name` (`name`)
);

CREATE TABLE IF NOT EXISTS `ohcl_resolution` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `resolution` varchar(5) NOT NULL,

  UNIQUE KEY `unique_resolution` (`resolution`)
);

CREATE TABLE IF NOT EXISTS `ohcl_mapping_broker_resolution` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `broker_id` integer,
  `resolution_id` integer,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `resolution` varchar(5) NOT NULL,

  UNIQUE KEY `unique_broker_resolution` (`broker_id`, `resolution_id`)
);

CREATE TABLE IF NOT EXISTS `ohcl_broker_limitation` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `broker_id` integer,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,

  -- Limit how anonymous users can see data
  `guest_max_history_days` integer DEFAULT 7,
  `guest_invisible` boolean DEFAULT FALSE,

  UNIQUE KEY `unique_broker` (`broker_id`)
);

CREATE TABLE IF NOT EXISTS `ohcl_symbols` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `broker_id` integer NOT NULL,
  `product_id` integer NOT NULL,
  `name` varchar(255) NOT NULL,
  `symbol` varchar(50) NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,

  UNIQUE KEY `unique_symbol_per_broker` (`broker_id`, `product_id`, `symbol`)
);

CREATE TABLE IF NOT EXISTS `ohcl_price_current` (
  `id` integer PRIMARY KEY AUTO_INCREMENT, -- Link directly to ohcl_mapping_product_in_store_to_symbol.id
  `buy` float NOT NULL DEFAULT '0',
  `sell` float NOT NULL DEFAULT '0',
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS `ohcl_price_history` (
  `id` bigint PRIMARY KEY AUTO_INCREMENT,
  `symbol_id` integer NOT NULL, -- Link directly to ohcl_mapping_product_in_store_to_symbol.id
  `buy` float NOT NULL DEFAULT '0',
  `sell` float NOT NULL DEFAULT '0',
  `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS `ohcl_mapping_product_in_store_to_symbol` (
  `id` integer AUTO_INCREMENT PRIMARY KEY,
  `symbol` integer, -- Link directly to ohcl_symbols.id
  `store` integer NOT NULL, -- Link directly to ohcl_store_locations.id
  `product_name` varchar(500) NOT NULL,
  `alias` varchar(500),
  `layer` integer NOT NULL DEFAULT '0',
  `location` int,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS `ohcl_product_anchors` (
  `id` integer PRIMARY KEY NOT NULL, -- Link directly to ohcl_mapping_product_in_store_to_symbol.id
  `store` integer NOT NULL, -- Link directly to ohcl_stores.id
  `symbol` integer NOT NULL, -- Link directly to ohcl_symbols.id
  `scope` integer NOT NULL DEFAULT '0',
  `description` varchar(200),
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,

  UNIQUE KEY `unique_store_symbol` (`store`, `symbol`)
);

CREATE TABLE IF NOT EXISTS `ohcl_stores` (
  `id` integer AUTO_INCREMENT PRIMARY KEY,
  `name` varchar(500) NOT NULL,
  `website` varchar(200),
  `phone` varchar(80),
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,

  UNIQUE KEY `unique_ohcl_stores_name` (`name`)
);

CREATE TABLE IF NOT EXISTS `ohcl_store_locations` (
  `id` integer AUTO_INCREMENT PRIMARY KEY,
  `store` integer NOT NULL,
  `address_line` varchar(500),
  `district` varchar(100),
  `province` varchar(100),
  `latitude` float NOT NULL DEFAULT '0',
  `longitude` float NOT NULL DEFAULT '0',
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,

  UNIQUE KEY `unique_address` (`address_line`, `district`, `province`)
);

CREATE TABLE IF NOT EXISTS `ohcl_bank_interest_rate_events` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `bank` VARCHAR(255) NOT NULL,
  `channel` integer NOT NULL DEFAULT 0,
  `rate_1` float,
  `rate_3` float,
  `rate_6` float,
  `rate_9` float,
  `rate_12` float,
  INDEX `idx_bank_channel` (`bank`, `channel`)
);

CREATE TABLE IF NOT EXISTS `ohcl_bank_interest_rate` (
  `bank` VARCHAR(255) NOT NULL,
  `channel` integer NOT NULL DEFAULT 0,
  `rate_1` float,
  `rate_3` float,
  `rate_6` float,
  `rate_9` float,
  `rate_12` float,
  PRIMARY KEY (`bank`, `channel`)
);

ALTER TABLE ohcl_stores CONVERT TO CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
ALTER TABLE ohcl_store_locations CONVERT TO CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
ALTER TABLE ohcl_mapping_product_in_store_to_symbol CONVERT TO CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `ohcl_pine_builtin` (
  `id` INTEGER AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `namespace` VARCHAR(255) NOT NULL,
  `service` VARCHAR(255) NOT NULL,
  `structure` JSON NOT NULL,
  UNIQUE KEY `unique_pine_builtin_namespace_service` (`namespace`, `service`),
  CONSTRAINT `fk_ohcl_pine_builtin_tenant`
    FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);

-- Reconcile legacy production ohcl tables (idempotent via information_schema).
DROP PROCEDURE IF EXISTS lazycat_reconcile_ohcl;
DELIMITER //
CREATE PROCEDURE lazycat_reconcile_ohcl()
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_products' AND COLUMN_NAME = 'stored'
  ) THEN
    ALTER TABLE `ohcl_products` ADD COLUMN `stored` boolean NOT NULL DEFAULT FALSE AFTER `enabled`;
  END IF;
  UPDATE `ohcl_products` SET `stored` = FALSE WHERE `stored` IS NULL;
  ALTER TABLE `ohcl_products` MODIFY COLUMN `stored` boolean NOT NULL DEFAULT FALSE;

  DELETE a FROM `ohcl_product_anchors` a
    INNER JOIN `ohcl_product_anchors` b
      ON a.`store` = b.`store` AND a.`symbol` = b.`symbol` AND a.`id` < b.`id`;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_product_anchors'
      AND INDEX_NAME = 'unique_store_symbol'
  ) THEN
    ALTER TABLE `ohcl_product_anchors` ADD UNIQUE KEY `unique_store_symbol` (`store`, `symbol`);
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_store_locations'
      AND INDEX_NAME = 'idx_store_locations_province_store'
  ) THEN
    ALTER TABLE `ohcl_store_locations` ADD INDEX `idx_store_locations_province_store` (`province`, `store`);
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_mapping_product_in_store_to_symbol'
      AND INDEX_NAME = 'idx_mapping_loc_null_id_store'
  ) THEN
    ALTER TABLE `ohcl_mapping_product_in_store_to_symbol`
      ADD INDEX `idx_mapping_loc_null_id_store` (`id`, `store`);
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'ohcl_mapping_product_in_store_to_symbol'
      AND INDEX_NAME = 'ohcl_mapping_product_in_store_to_symbol_unique'
  ) THEN
    ALTER TABLE `ohcl_mapping_product_in_store_to_symbol`
      ADD UNIQUE KEY `ohcl_mapping_product_in_store_to_symbol_unique` (`store`, `symbol`, `product_name`);
  END IF;
END//
DELIMITER ;
CALL lazycat_reconcile_ohcl();
DROP PROCEDURE lazycat_reconcile_ohcl;

-- SimpleFX broker metadata (global, tenant-independent).
INSERT IGNORE INTO `ohcl_brokers` (`name`, `alias`) VALUES ('simplefx', NULL);
INSERT IGNORE INTO `ohcl_mapping_broker_resolution` (`broker_id`, `resolution_id`, `resolution`)
SELECT b.`id`, r.`id`, v.`resolution`
FROM `ohcl_brokers` b
JOIN (
  SELECT 1 AS `id`, '1D' AS `resolution`
  UNION ALL SELECT 2, '1H'
  UNION ALL SELECT 3, '4H'
  UNION ALL SELECT 4, '1M'
  UNION ALL SELECT 5, '5m'
  UNION ALL SELECT 6, '1m'
  UNION ALL SELECT 7, '1W'
) v ON TRUE
JOIN `ohcl_resolution` r ON r.`id` = v.`id`
WHERE b.`name` = 'simplefx';
