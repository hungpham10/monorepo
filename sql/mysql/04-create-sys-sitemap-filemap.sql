-- sys_sitemap: bảng sitemap entries per tenant (MySQL version)
CREATE TABLE IF NOT EXISTS `sys_sitemap` (
    `id` BIGINT PRIMARY KEY AUTO_INCREMENT,
    `tenant_id` BIGINT NOT NULL,
    `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    `loc` VARCHAR(500) NOT NULL,
    `freq` VARCHAR(100) NOT NULL DEFAULT 'weekly',
    `priority` DOUBLE NOT NULL DEFAULT 0.5,
    `hidden` BOOLEAN NOT NULL DEFAULT TRUE,
    `required_role_id` BIGINT DEFAULT NULL,

    UNIQUE KEY `uk_tenant_loc` (`tenant_id`, `loc`),
    CONSTRAINT `fk_sys_sitemap_role` FOREIGN KEY (`required_role_id`) REFERENCES `sys_role`(`id`) ON DELETE SET NULL
);

-- sys_filemap: bảng file path mapping per tenant (MySQL version)
CREATE TABLE IF NOT EXISTS `sys_filemap` (
    `id` BIGINT PRIMARY KEY AUTO_INCREMENT,
    `tenant_id` BIGINT NOT NULL,
    `created_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
    `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    `src` VARCHAR(500) NOT NULL,
    `dest` VARCHAR(500) NOT NULL,
    `mode` VARCHAR(16) NOT NULL DEFAULT 's3',
    `required_role_id` BIGINT DEFAULT NULL,

    UNIQUE KEY `uk_tenant_src` (`tenant_id`, `src`),
    CONSTRAINT `fk_sys_filemap_role` FOREIGN KEY (`required_role_id`) REFERENCES `sys_role`(`id`) ON DELETE SET NULL,
    CONSTRAINT `ck_sys_filemap_src` CHECK (`src` LIKE '/%' AND `src` NOT LIKE '%..%'),
    CONSTRAINT `ck_sys_filemap_mode` CHECK (`mode` IN ('s3','redirect')),
    CONSTRAINT `ck_sys_filemap_prefix_s3` CHECK (`src` NOT LIKE '%/' OR `mode` = 's3'),
    CONSTRAINT `ck_sys_filemap_redirect_url` CHECK (`mode` <> 'redirect' OR `dest` REGEXP '^https?://')
);

-- Reconcile legacy production shape (idempotent via information_schema).
DROP PROCEDURE IF EXISTS lazycat_reconcile_sitemap_filemap;
DELIMITER //
CREATE PROCEDURE lazycat_reconcile_sitemap_filemap()
BEGIN
  DECLARE v_count INT DEFAULT 0;
  DECLARE v_len BIGINT DEFAULT NULL;
  DECLARE v_charset VARCHAR(64) DEFAULT NULL;
  DECLARE v_charset_maxlen INT DEFAULT NULL;
  DECLARE v_loc_type VARCHAR(64) DEFAULT NULL;
  DECLARE v_src_type VARCHAR(64) DEFAULT NULL;
  DECLARE v_dest_type VARCHAR(64) DEFAULT NULL;
  DECLARE v_loc_prefix_len INT DEFAULT NULL;
  DECLARE v_src_prefix_len INT DEFAULT NULL;

  -- sys_sitemap
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_sitemap' AND COLUMN_NAME = 'hidden'
  ) THEN
    ALTER TABLE `sys_sitemap` ADD COLUMN `hidden` BOOLEAN NULL AFTER `priority`;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_sitemap' AND COLUMN_NAME = 'required_role_id'
  ) THEN
    ALTER TABLE `sys_sitemap` ADD COLUMN `required_role_id` BIGINT DEFAULT NULL AFTER `hidden`;
  END IF;

  UPDATE `sys_sitemap` SET `hidden` = FALSE WHERE `hidden` IS NULL;
  UPDATE `sys_sitemap` SET `freq` = 'weekly' WHERE `freq` IS NULL;
  UPDATE `sys_sitemap` SET `priority` = 0.5 WHERE `priority` IS NULL;

  SELECT COUNT(*) INTO v_count FROM `sys_sitemap` WHERE `tenant_id` IS NULL OR `loc` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_sitemap has rows with NULL tenant_id/loc';
  END IF;
  SELECT COUNT(*) INTO v_count FROM `sys_sitemap` WHERE `hidden` = TRUE AND `required_role_id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_sitemap has hidden rows without required_role_id';
  END IF;
  SELECT COUNT(*) INTO v_count
  FROM `sys_sitemap` s LEFT JOIN `sys_role` r ON r.`id` = s.`required_role_id`
  WHERE s.`required_role_id` IS NOT NULL AND r.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_sitemap has rows whose required_role_id does not exist in sys_role';
  END IF;

  SELECT COLUMN_TYPE, CHARACTER_MAXIMUM_LENGTH, CHARACTER_SET_NAME INTO v_loc_type, v_len, v_charset
  FROM information_schema.COLUMNS
  WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_sitemap' AND COLUMN_NAME = 'loc';
  IF v_loc_type IS NULL OR (v_loc_type LIKE 'varchar%' AND v_len < 500) THEN
    SET v_loc_type = 'varchar(500)';
  END IF;
  SET v_charset_maxlen = NULL;
  SELECT MAXLEN INTO v_charset_maxlen FROM information_schema.CHARACTER_SETS
  WHERE CHARACTER_SET_NAME = v_charset;
  IF v_len IS NOT NULL AND v_charset_maxlen IS NOT NULL
     AND 8 + v_len * v_charset_maxlen > 3072 THEN
    SET v_loc_prefix_len := LEAST(v_len, 700);
  END IF;

  ALTER TABLE `sys_sitemap`
    MODIFY COLUMN `tenant_id` BIGINT NOT NULL,
    MODIFY COLUMN `freq` VARCHAR(100) NOT NULL DEFAULT 'weekly',
    MODIFY COLUMN `priority` DOUBLE NOT NULL DEFAULT 0.5,
    MODIFY COLUMN `hidden` BOOLEAN NOT NULL DEFAULT TRUE;
  SET @lazycat_ddl = CONCAT('ALTER TABLE `sys_sitemap` MODIFY COLUMN `loc` ', v_loc_type, ' NOT NULL');
  PREPARE lazycat_stmt FROM @lazycat_ddl;
  EXECUTE lazycat_stmt;
  DEALLOCATE PREPARE lazycat_stmt;

  DELETE a FROM `sys_sitemap` a
    INNER JOIN `sys_sitemap` b
      ON a.`tenant_id` = b.`tenant_id` AND a.`loc` = b.`loc` AND a.`id` < b.`id`;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_sitemap'
      AND INDEX_NAME IN ('uk_tenant_loc', 'uk_sys_sitemap_tenant_loc', 'uq_sys_sitemap_tenant_loc')
  ) THEN
    IF v_loc_prefix_len IS NULL THEN
      SET @lazycat_ddl = 'ALTER TABLE `sys_sitemap` ADD UNIQUE KEY `uk_tenant_loc` (`tenant_id`, `loc`)';
    ELSE
      SET @lazycat_ddl = CONCAT(
        'ALTER TABLE `sys_sitemap` ADD UNIQUE KEY `uk_tenant_loc` (`tenant_id`, `loc`(',
        v_loc_prefix_len, '))');
    END IF;
    PREPARE lazycat_stmt FROM @lazycat_ddl;
    EXECUTE lazycat_stmt;
    DEALLOCATE PREPARE lazycat_stmt;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_sitemap'
      AND COLUMN_NAME = 'required_role_id' AND REFERENCED_TABLE_NAME = 'sys_role'
  ) THEN
    ALTER TABLE `sys_sitemap` ADD CONSTRAINT `fk_sys_sitemap_role`
      FOREIGN KEY (`required_role_id`) REFERENCES `sys_role`(`id`) ON DELETE SET NULL;
  END IF;

  -- sys_filemap
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap' AND COLUMN_NAME = 'mode'
  ) THEN
    ALTER TABLE `sys_filemap` ADD COLUMN `mode` VARCHAR(16) NOT NULL DEFAULT 's3' AFTER `dest`;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.COLUMNS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap' AND COLUMN_NAME = 'required_role_id'
  ) THEN
    ALTER TABLE `sys_filemap` ADD COLUMN `required_role_id` BIGINT DEFAULT NULL AFTER `mode`;
  END IF;

  UPDATE `sys_filemap` SET `mode` = 's3' WHERE `mode` IS NULL;
  SELECT COUNT(*) INTO v_count FROM `sys_filemap` WHERE `tenant_id` IS NULL OR `src` IS NULL OR `dest` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_filemap has rows with NULL tenant_id/src/dest';
  END IF;
  -- Legacy production rows stored relative src paths ("a/b" instead of "/a/b").
  UPDATE `sys_filemap` SET `src` = CONCAT('/', `src`) WHERE `src` NOT LIKE '/%';
  SELECT COUNT(*) INTO v_count FROM `sys_filemap` WHERE `src` NOT LIKE '/%' OR `src` LIKE '%..%';
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_filemap has invalid src path (must start with / and not contain ..)';
  END IF;
  SELECT COUNT(*) INTO v_count FROM `sys_filemap` WHERE `mode` NOT IN ('s3','redirect');
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_filemap has invalid mode; expected s3 or redirect';
  END IF;
  SELECT COUNT(*) INTO v_count FROM `sys_filemap` WHERE `src` LIKE '%/' AND `mode` <> 's3';
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_filemap has non-s3 row with prefix src ending in /';
  END IF;
  SELECT COUNT(*) INTO v_count FROM `sys_filemap` WHERE `mode` = 'redirect' AND `dest` NOT REGEXP '^https?://';
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_filemap has redirect row with non-http(s) dest';
  END IF;
  SELECT COUNT(*) INTO v_count
  FROM `sys_filemap` f LEFT JOIN `sys_role` r ON r.`id` = f.`required_role_id`
  WHERE f.`required_role_id` IS NOT NULL AND r.`id` IS NULL;
  IF v_count > 0 THEN
    SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'sys_filemap has rows whose required_role_id does not exist in sys_role';
  END IF;

  -- Preserve legacy width (production src/dest were VARCHAR(2048)); never shrink.
  SELECT COLUMN_TYPE, CHARACTER_MAXIMUM_LENGTH, CHARACTER_SET_NAME INTO v_src_type, v_len, v_charset
  FROM information_schema.COLUMNS
  WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap' AND COLUMN_NAME = 'src';
  IF v_src_type IS NULL OR (v_src_type LIKE 'varchar%' AND v_len < 500) THEN
    SET v_src_type = 'varchar(500)';
  END IF;
  SET v_charset_maxlen = NULL;
  SELECT MAXLEN INTO v_charset_maxlen FROM information_schema.CHARACTER_SETS
  WHERE CHARACTER_SET_NAME = v_charset;
  IF v_len IS NOT NULL AND v_charset_maxlen IS NOT NULL
     AND 8 + v_len * v_charset_maxlen > 3072 THEN
    SET v_src_prefix_len := LEAST(v_len, 700);
  END IF;
  SELECT COLUMN_TYPE, CHARACTER_MAXIMUM_LENGTH INTO v_dest_type, v_len
  FROM information_schema.COLUMNS
  WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap' AND COLUMN_NAME = 'dest';
  IF v_dest_type IS NULL OR (v_dest_type LIKE 'varchar%' AND v_len < 500) THEN
    SET v_dest_type = 'varchar(500)';
  END IF;

  ALTER TABLE `sys_filemap`
    MODIFY COLUMN `tenant_id` BIGINT NOT NULL,
    MODIFY COLUMN `mode` VARCHAR(16) NOT NULL DEFAULT 's3';
  SET @lazycat_ddl = CONCAT('ALTER TABLE `sys_filemap` MODIFY COLUMN `src` ', v_src_type,
    ' NOT NULL, MODIFY COLUMN `dest` ', v_dest_type, ' NOT NULL');
  PREPARE lazycat_stmt FROM @lazycat_ddl;
  EXECUTE lazycat_stmt;
  DEALLOCATE PREPARE lazycat_stmt;

  DELETE a FROM `sys_filemap` a
    INNER JOIN `sys_filemap` b
      ON a.`tenant_id` = b.`tenant_id` AND a.`src` = b.`src` AND a.`id` < b.`id`;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.STATISTICS
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND INDEX_NAME IN ('uk_tenant_src', 'uk_sys_filemap_tenant_src')
  ) THEN
    IF v_src_prefix_len IS NULL THEN
      SET @lazycat_ddl = 'ALTER TABLE `sys_filemap` ADD UNIQUE KEY `uk_tenant_src` (`tenant_id`, `src`)';
    ELSE
      SET @lazycat_ddl = CONCAT(
        'ALTER TABLE `sys_filemap` ADD UNIQUE KEY `uk_tenant_src` (`tenant_id`, `src`(',
        v_src_prefix_len, '))');
    END IF;
    PREPARE lazycat_stmt FROM @lazycat_ddl;
    EXECUTE lazycat_stmt;
    DEALLOCATE PREPARE lazycat_stmt;
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM information_schema.KEY_COLUMN_USAGE
    WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND COLUMN_NAME = 'required_role_id' AND REFERENCED_TABLE_NAME = 'sys_role'
  ) THEN
    ALTER TABLE `sys_filemap` ADD CONSTRAINT `fk_sys_filemap_role`
      FOREIGN KEY (`required_role_id`) REFERENCES `sys_role`(`id`) ON DELETE SET NULL;
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_src'
  ) THEN
    ALTER TABLE `sys_filemap` ADD CONSTRAINT `ck_sys_filemap_src`
      CHECK (`src` LIKE '/%' AND `src` NOT LIKE '%..%');
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_mode'
  ) THEN
    ALTER TABLE `sys_filemap` ADD CONSTRAINT `ck_sys_filemap_mode`
      CHECK (`mode` IN ('s3','redirect'));
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_prefix_s3'
  ) THEN
    ALTER TABLE `sys_filemap` ADD CONSTRAINT `ck_sys_filemap_prefix_s3`
      CHECK (`src` NOT LIKE '%/' OR `mode` = 's3');
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_redirect_url'
  ) THEN
    ALTER TABLE `sys_filemap` ADD CONSTRAINT `ck_sys_filemap_redirect_url`
      CHECK (`mode` <> 'redirect' OR `dest` REGEXP '^https?://');
  END IF;
END//
DELIMITER ;
CALL lazycat_reconcile_sitemap_filemap();
DROP PROCEDURE lazycat_reconcile_sitemap_filemap;
