-- Bảng ohcl_*: port từ algorithm/sql/mysql/02 (investing). Logic: crates/features/investing.
CREATE TABLE IF NOT EXISTS `ohcl_products` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `broker_id` integer,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `name` varchar(500) NOT NULL,
  `enabled` boolean DEFAULT FALSE,

  UNIQUE KEY `unique_ohcl_products_name` (`broker_id`, `name`)
);

CREATE TABLE IF NOT EXISTS `ohcl_brokers` (
  `id` integer PRIMARY KEY AUTO_INCREMENT,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `name` varchar(100) NOT NULL,
  `alias` integer DEFAULT NULL,

  UNIQUE KEY `unique_ohcl_products_name` (`broker_id`, `name`)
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
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS `ohcl_mapping_product_in_store_to_symbol` (
  `id` integer PRIMARY KEY NOT NULL,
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
  `id` integer PRIMARY KEY NOT NULL,
  `name` varchar(500) NOT NULL,
  `website` varchar(200),
  `phone` varchar(40),
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,

  UNIQUE KEY `unique_ohcl_products_name` (`broker_id`, `name`)
);

CREATE TABLE IF NOT EXISTS `ohcl_store_locations` (
  `id` integer PRIMARY KEY NOT NULL,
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

CREATE TABLE IF NOT EXISTS `ohcl_indicators` (
  `id` BIGINT AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `name` VARCHAR(255) NOT NULL,
  `stable_state` BIGINT NOT NULL DEFAULT 0,
  `current_state` BIGINT NOT NULL DEFAULT 0,
  `description` VARCHAR(255),
  `source` VARCHAR(1000),
  `context` JSON,
  UNIQUE KEY `unique_ohcl_indicators_name` (`tenant_id`, `name`)
);

CREATE TABLE IF NOT EXISTS `ohcl_update_indicator_events` (
  `id` BIGINT AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `indicator` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `previous_state` INTEGER NOT NULL,
  `current_state` INTEGER NOT NULL,
  `source` VARCHAR(1000) NOT NULL,
  UNIQUE KEY `unique_indicator` (`indicator`, `previous_state`, `current_state`)
);

CREATE TABLE IF NOT EXISTS `ohcl_pine_builtin` (
  `id` INTEGER AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `namespace` VARCHAR(255) NOT NULL,
  `service` VARCHAR(255) NOT NULL,
  `structure` JSON NOT NULL,
  UNIQUE KEY `unique_pine_builtin_namespace_service` (`namespace`, `service`)
);
