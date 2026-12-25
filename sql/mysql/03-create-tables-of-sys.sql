-- Bảng sys_*: chỉ 4 bảng phục vụ admin entity (tenant + token management).
-- Mọi query của Admin đều đi qua 4 bảng này (xem docs/architecture.md §10).

CREATE TABLE IF NOT EXISTS `sys_tenant` (
  `host` VARCHAR(200) PRIMARY KEY,
  `id` BIGINT NOT NULL,
  `brand` VARCHAR(200) NOT NULL DEFAULT '',
  `theme` JSON NOT NULL DEFAULT ('{}'),
  `active` BOOLEAN NOT NULL DEFAULT TRUE,
  `static_cache_ttl_secs` INT NOT NULL DEFAULT 60 COMMENT 'TTL HTML cache frontend/nginx (giây, 0 = no-store)',
  `jwt_mode` VARCHAR(20) DEFAULT NULL,
  `jwt_secret` BIGINT DEFAULT NULL COMMENT 'Trỏ tới sys_token_map.id',
  `oidc_jwks_url` VARCHAR(500) DEFAULT NULL,
  `oidc_issuer` VARCHAR(255) DEFAULT NULL,
  `oidc_client_id` VARCHAR(255) DEFAULT NULL COMMENT 'Client ID công khai (chuỗi)',
  `oidc_client_secret` BIGINT DEFAULT NULL COMMENT 'Trỏ tới sys_token_map.id',
  `oidc_expected_alg` VARCHAR(10) DEFAULT NULL,
  `session_secret` BIGINT DEFAULT NULL COMMENT 'Trỏ tới sys_token_map.id',
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  UNIQUE KEY `uk_sys_tenant_id` (`id`)
);

-- Reconcile legacy sys_tenant BEFORE creating dependent tables whose FKs
-- reference sys_tenant(id) (MySQL requires the referenced key to exist).
DROP PROCEDURE IF EXISTS lazycat_reconcile_sys_tenant;
DELIMITER //
CREATE PROCEDURE lazycat_reconcile_sys_tenant()
BEGIN
  DECLARE v_count INT DEFAULT 0;

  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant' AND COLUMN_NAME = 'brand'
  ) THEN
    ALTER TABLE `sys_tenant` ADD COLUMN `brand` VARCHAR(200) NOT NULL DEFAULT '' AFTER `id`;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant' AND COLUMN_NAME = 'theme'
  ) THEN
    ALTER TABLE `sys_tenant` ADD COLUMN `theme` JSON NOT NULL DEFAULT ('{}') AFTER `brand`;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant' AND COLUMN_NAME = 'active'
  ) THEN
    ALTER TABLE `sys_tenant` ADD COLUMN `active` BOOLEAN NOT NULL DEFAULT TRUE AFTER `theme`;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant' AND COLUMN_NAME = 'static_cache_ttl_secs'
  ) THEN
    ALTER TABLE `sys_tenant` ADD COLUMN `static_cache_ttl_secs` INT NOT NULL DEFAULT 60 AFTER `active`;
  END IF;

  UPDATE `sys_tenant` SET `brand` = '' WHERE `brand` IS NULL;
  UPDATE `sys_tenant` SET `theme` = '{}' WHERE `theme` IS NULL;
  UPDATE `sys_tenant` SET `active` = TRUE WHERE `active` IS NULL;
  UPDATE `sys_tenant` SET `static_cache_ttl_secs` = 60 WHERE `static_cache_ttl_secs` IS NULL;
  ALTER TABLE `sys_tenant`
    MODIFY COLUMN `brand` VARCHAR(200) NOT NULL DEFAULT '',
    MODIFY COLUMN `theme` JSON NOT NULL DEFAULT ('{}'),
    MODIFY COLUMN `active` BOOLEAN NOT NULL DEFAULT TRUE,
    MODIFY COLUMN `static_cache_ttl_secs` INT NOT NULL DEFAULT 60;

  SELECT COUNT(*) INTO v_count FROM `sys_tenant` WHERE `id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_tenant has rows with NULL id; resolve them before adding unique key';
  END IF;
  SELECT COUNT(*) INTO v_count
  FROM (SELECT `id` FROM `sys_tenant` GROUP BY `id` HAVING COUNT(*) > 1) d;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_tenant has duplicate id values; resolve them before adding unique key';
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant'
      AND NON_UNIQUE = 0 AND COLUMN_NAME = 'id' AND SEQ_IN_INDEX = 1
  ) THEN
    ALTER TABLE `sys_tenant` ADD UNIQUE KEY `uk_sys_tenant_id` (`id`);
  END IF;
END//
DELIMITER ;
CALL lazycat_reconcile_sys_tenant();
DROP PROCEDURE lazycat_reconcile_sys_tenant;

CREATE TABLE IF NOT EXISTS `sys_host_slug` (
  `host` VARCHAR(200) NOT NULL,
  `slug` VARCHAR(63) NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`host`, `slug`),
  CONSTRAINT `fk_sys_host_slug_host` FOREIGN KEY (`host`) REFERENCES `sys_tenant`(`host`) ON DELETE CASCADE,
  CONSTRAINT `ck_sys_host_slug_slug` CHECK (`slug` REGEXP '^[a-z0-9-]+$')
);

-- Backfill missing host slugs (MVP slug = first DNS label), preserving existing
-- slugs. Fail if a tenant has no slug and its first label is invalid/reserved.
DROP PROCEDURE IF EXISTS lazycat_backfill_host_slug;
DELIMITER //
CREATE PROCEDURE lazycat_backfill_host_slug()
BEGIN
  DECLARE v_done INT DEFAULT 0;
  DECLARE v_host VARCHAR(200);
  DECLARE v_slug VARCHAR(63);
  DECLARE cur CURSOR FOR
    SELECT t.host
    FROM sys_tenant t
    WHERE NOT EXISTS (SELECT 1 FROM sys_host_slug s WHERE s.host = t.host)
    ORDER BY t.host;
  DECLARE CONTINUE HANDLER FOR NOT FOUND SET v_done = 1;

  OPEN cur;
  read_loop: LOOP
    FETCH cur INTO v_host;
    IF v_done = 1 THEN
      LEAVE read_loop;
    END IF;
    SET v_slug = SUBSTRING_INDEX(LOWER(v_host), '.', 1);
    IF v_slug REGEXP '^[a-z0-9]([a-z0-9-]*[a-z0-9])?$'
       AND v_slug NOT IN ('admin', 'webhook', 'healthz', 'metrics', 's', 'img', 'api') THEN
      INSERT INTO sys_host_slug (host, slug)
      VALUES (v_host, v_slug)
      ON DUPLICATE KEY UPDATE slug = VALUES(slug);
    ELSE
      SIGNAL SQLSTATE '45000'
        SET MESSAGE_TEXT = 'Cannot derive a valid sys_host_slug.slug for a tenant host';
    END IF;
  END LOOP;
  CLOSE cur;
END//
DELIMITER ;
CALL lazycat_backfill_host_slug();
DROP PROCEDURE lazycat_backfill_host_slug;

CREATE TABLE IF NOT EXISTS `sys_oidc` (
  `id` BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `name` VARCHAR(100) NOT NULL,
  `jwt_mode` VARCHAR(20) DEFAULT NULL,
  `jwt_secret` BIGINT DEFAULT NULL,
  `oidc_jwks_url` VARCHAR(500) DEFAULT NULL,
  `oidc_issuer` VARCHAR(255) DEFAULT NULL,
  `oidc_client_id` VARCHAR(255) DEFAULT NULL,
  `oidc_client_secret` BIGINT DEFAULT NULL,
  `oidc_expected_alg` VARCHAR(10) DEFAULT NULL,
  `session_secret` BIGINT DEFAULT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  UNIQUE KEY `uk_sys_oidc_tenant_name` (`tenant_id`, `name`),
  CONSTRAINT `fk_sys_oidc_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_token_map` (
  `id` BIGINT AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `service` VARCHAR(200) NOT NULL,
  `token` VARBINARY(1024) NOT NULL,
  UNIQUE KEY `uk_tenant_service` (`tenant_id`, `service`),
  CONSTRAINT `fk_sys_token_map_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_user` (
  `id` BIGINT AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `user_id` VARCHAR(255) NOT NULL,
  `token_hash` VARCHAR(64) NOT NULL COMMENT 'Chỉ lưu sha256 hex, plaintext được mã hoá trong sys_token_map',
  `token_id` BIGINT DEFAULT NULL COMMENT 'Trỏ tới sys_token_map.id (nullable — plaintext NOT stored)',
  `expires_at` TIMESTAMP NULL DEFAULT NULL,
  `revoked_at` TIMESTAMP NULL DEFAULT NULL,
  `last_used_at` TIMESTAMP NULL DEFAULT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  UNIQUE KEY `uk_user_tenant_user` (`tenant_id`, `user_id`),
  UNIQUE KEY `uk_user_token_hash` (`token_hash`),
  CONSTRAINT `fk_sys_user_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_role` (
  `id` BIGINT AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `name` VARCHAR(100) NOT NULL,
  `parent_id` BIGINT DEFAULT NULL,
  `permissions` JSON NOT NULL DEFAULT ('[]'),
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  UNIQUE KEY `uk_sys_role_tenant_name` (`tenant_id`, `name`),
  CONSTRAINT `fk_sys_role_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_sys_role_parent` FOREIGN KEY (`parent_id`) REFERENCES `sys_role`(`id`) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS `sys_role_map` (
  `id` BIGINT AUTO_INCREMENT PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `oidc_claim` VARCHAR(100) NOT NULL,
  `claim_value` VARCHAR(255) NOT NULL,
  `role_id` BIGINT NOT NULL,
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  UNIQUE KEY `uk_sys_role_map` (`tenant_id`, `oidc_claim`, `claim_value`),
  CONSTRAINT `fk_sys_role_map_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_sys_role_map_role` FOREIGN KEY (`role_id`) REFERENCES `sys_role`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_key_version` (
  `id` BIGINT AUTO_INCREMENT PRIMARY KEY,
  `key_hash` VARCHAR(64) NOT NULL UNIQUE,
  `state` VARCHAR(16) NOT NULL DEFAULT 'active',
  `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
  `retired_at` TIMESTAMP NULL DEFAULT NULL
);

-- MySQL uses ON UPDATE CURRENT_TIMESTAMP, no separate triggers needed.
-- Reconcile legacy production schemas (idempotent via information_schema checks).
DROP PROCEDURE IF EXISTS lazycat_reconcile_sys;
DELIMITER //
CREATE PROCEDURE lazycat_reconcile_sys()
BEGIN
  DECLARE v_count INT DEFAULT 0;

  -- sys_tenant was already reconciled above (before dependent FKs exist).
  -- sys_oidc: dedupe + unique + FK tenant + auto_increment id.
  SELECT COUNT(*) INTO v_count FROM `sys_oidc` WHERE `id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_oidc has rows with NULL id; resolve them before adding primary/auto_increment';
  END IF;
  SELECT COUNT(*) INTO v_count
  FROM (SELECT `id` FROM `sys_oidc` GROUP BY `id` HAVING COUNT(*) > 1) d;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_oidc has duplicate id values; resolve them before adding primary/auto_increment';
  END IF;

  DELETE a FROM `sys_oidc` a
    INNER JOIN `sys_oidc` b
      ON a.`tenant_id` = b.`tenant_id` AND a.`name` = b.`name` AND a.`id` < b.`id`;

  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_oidc'
      AND COLUMN_NAME = 'id' AND SEQ_IN_INDEX = 1
  ) THEN
    ALTER TABLE `sys_oidc` ADD UNIQUE KEY `uk_sys_oidc_id` (`id`);
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_oidc'
      AND INDEX_NAME = 'uk_sys_oidc_tenant_name'
  ) THEN
    ALTER TABLE `sys_oidc` ADD UNIQUE KEY `uk_sys_oidc_tenant_name` (`tenant_id`, `name`);
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_oidc' AND COLUMN_NAME = 'id'
      AND EXTRA LIKE '%auto_increment%'
  ) THEN
    ALTER TABLE `sys_oidc` MODIFY COLUMN `id` BIGINT NOT NULL AUTO_INCREMENT;
  END IF;
  SELECT COUNT(*) INTO v_count
  FROM `sys_oidc` o LEFT JOIN `sys_tenant` t ON t.`id` = o.`tenant_id`
  WHERE t.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_oidc has rows referencing a missing tenant';
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_oidc'
      AND COLUMN_NAME = 'tenant_id' AND REFERENCED_TABLE_NAME = 'sys_tenant'
  ) THEN
    ALTER TABLE `sys_oidc` ADD CONSTRAINT `fk_sys_oidc_tenant`
      FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE;
  END IF;

  -- sys_token_map: tenant_id must be NOT NULL.
  SELECT COUNT(*) INTO v_count FROM `sys_token_map` WHERE `tenant_id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_token_map has rows with NULL tenant_id';
  END IF;
  SELECT COUNT(*) INTO v_count
  FROM `sys_token_map` tm LEFT JOIN `sys_tenant` t ON t.`id` = tm.`tenant_id`
  WHERE tm.`tenant_id` IS NOT NULL AND t.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_token_map has rows referencing a missing tenant';
  END IF;
  ALTER TABLE `sys_token_map` MODIFY COLUMN `tenant_id` BIGINT NOT NULL;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_token_map'
      AND COLUMN_NAME = 'tenant_id' AND REFERENCED_TABLE_NAME = 'sys_tenant'
  ) THEN
    ALTER TABLE `sys_token_map` ADD CONSTRAINT `fk_sys_token_map_tenant`
      FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE;
  END IF;

  -- FK secret → sys_token_map.id (D2.8, mirror Postgres)
  UPDATE `sys_tenant` SET `jwt_secret` = NULL
    WHERE `jwt_secret` IS NOT NULL AND `jwt_secret` NOT IN (SELECT `id` FROM `sys_token_map`);
  UPDATE `sys_tenant` SET `oidc_client_secret` = NULL
    WHERE `oidc_client_secret` IS NOT NULL AND `oidc_client_secret` NOT IN (SELECT `id` FROM `sys_token_map`);
  UPDATE `sys_tenant` SET `session_secret` = NULL
    WHERE `session_secret` IS NOT NULL AND `session_secret` NOT IN (SELECT `id` FROM `sys_token_map`);
  UPDATE `sys_oidc` SET `jwt_secret` = NULL
    WHERE `jwt_secret` IS NOT NULL AND `jwt_secret` NOT IN (SELECT `id` FROM `sys_token_map`);
  UPDATE `sys_oidc` SET `oidc_client_secret` = NULL
    WHERE `oidc_client_secret` IS NOT NULL AND `oidc_client_secret` NOT IN (SELECT `id` FROM `sys_token_map`);
  UPDATE `sys_oidc` SET `session_secret` = NULL
    WHERE `session_secret` IS NOT NULL AND `session_secret` NOT IN (SELECT `id` FROM `sys_token_map`);

  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant'
      AND COLUMN_NAME = 'jwt_secret' AND REFERENCED_TABLE_NAME = 'sys_token_map'
  ) THEN
    ALTER TABLE `sys_tenant` ADD CONSTRAINT `fk_sys_tenant_jwt_secret`
      FOREIGN KEY (`jwt_secret`) REFERENCES `sys_token_map` (`id`) ON DELETE SET NULL;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant'
      AND COLUMN_NAME = 'oidc_client_secret' AND REFERENCED_TABLE_NAME = 'sys_token_map'
  ) THEN
    ALTER TABLE `sys_tenant` ADD CONSTRAINT `fk_sys_tenant_oidc_secret`
      FOREIGN KEY (`oidc_client_secret`) REFERENCES `sys_token_map` (`id`) ON DELETE SET NULL;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_tenant'
      AND COLUMN_NAME = 'session_secret' AND REFERENCED_TABLE_NAME = 'sys_token_map'
  ) THEN
    ALTER TABLE `sys_tenant` ADD CONSTRAINT `fk_sys_tenant_session_secret`
      FOREIGN KEY (`session_secret`) REFERENCES `sys_token_map` (`id`) ON DELETE SET NULL;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_oidc'
      AND COLUMN_NAME = 'jwt_secret' AND REFERENCED_TABLE_NAME = 'sys_token_map'
  ) THEN
    ALTER TABLE `sys_oidc` ADD CONSTRAINT `fk_sys_oidc_jwt_secret`
      FOREIGN KEY (`jwt_secret`) REFERENCES `sys_token_map` (`id`) ON DELETE SET NULL;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_oidc'
      AND COLUMN_NAME = 'oidc_client_secret' AND REFERENCED_TABLE_NAME = 'sys_token_map'
  ) THEN
    ALTER TABLE `sys_oidc` ADD CONSTRAINT `fk_sys_oidc_client_secret`
      FOREIGN KEY (`oidc_client_secret`) REFERENCES `sys_token_map` (`id`) ON DELETE SET NULL;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_oidc'
      AND COLUMN_NAME = 'session_secret' AND REFERENCED_TABLE_NAME = 'sys_token_map'
  ) THEN
    ALTER TABLE `sys_oidc` ADD CONSTRAINT `fk_sys_oidc_session_secret`
      FOREIGN KEY (`session_secret`) REFERENCES `sys_token_map` (`id`) ON DELETE SET NULL;
  END IF;
END//
DELIMITER ;
CALL lazycat_reconcile_sys();
DROP PROCEDURE lazycat_reconcile_sys;
