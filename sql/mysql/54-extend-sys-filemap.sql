-- Extend sys_filemap for exact-file rules and external redirects (MySQL).
-- Idempotent via information_schema checks + dynamic DDL (MySQL 8 has no
-- ADD COLUMN IF NOT EXISTS / DROP CONSTRAINT IF EXISTS).
DROP PROCEDURE IF EXISTS lazycat_extend_sys_filemap;
DELIMITER //
CREATE PROCEDURE lazycat_extend_sys_filemap()
BEGIN
  DECLARE v_count INT DEFAULT 0;
  DECLARE v_len BIGINT DEFAULT NULL;
  DECLARE v_charset VARCHAR(64) DEFAULT NULL;
  DECLARE v_charset_maxlen INT DEFAULT NULL;
  DECLARE v_src_type VARCHAR(64) DEFAULT NULL;
  DECLARE v_dest_type VARCHAR(64) DEFAULT NULL;
  DECLARE v_src_prefix_len INT DEFAULT NULL;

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

  IF EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_src_prefix'
  ) THEN
    ALTER TABLE `sys_filemap` DROP CHECK `ck_sys_filemap_src_prefix`;
  END IF;
  IF EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_src'
  ) THEN
    ALTER TABLE `sys_filemap` DROP CHECK `ck_sys_filemap_src`;
  END IF;
  IF EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_mode'
  ) THEN
    ALTER TABLE `sys_filemap` DROP CHECK `ck_sys_filemap_mode`;
  END IF;
  IF EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_prefix_s3'
  ) THEN
    ALTER TABLE `sys_filemap` DROP CHECK `ck_sys_filemap_prefix_s3`;
  END IF;
  IF EXISTS (
    SELECT 1 FROM information_schema.TABLE_CONSTRAINTS
    WHERE CONSTRAINT_SCHEMA = DATABASE() AND TABLE_NAME = 'sys_filemap'
      AND CONSTRAINT_NAME = 'ck_sys_filemap_redirect_url'
  ) THEN
    ALTER TABLE `sys_filemap` DROP CHECK `ck_sys_filemap_redirect_url`;
  END IF;

  ALTER TABLE `sys_filemap`
    ADD CONSTRAINT `ck_sys_filemap_src` CHECK (`src` LIKE '/%' AND `src` NOT LIKE '%..%'),
    ADD CONSTRAINT `ck_sys_filemap_mode` CHECK (`mode` IN ('s3','redirect')),
    ADD CONSTRAINT `ck_sys_filemap_prefix_s3` CHECK (`src` NOT LIKE '%/' OR `mode` = 's3'),
    ADD CONSTRAINT `ck_sys_filemap_redirect_url` CHECK (`mode` <> 'redirect' OR `dest` REGEXP '^https?://');
END//
DELIMITER ;
CALL lazycat_extend_sys_filemap();
DROP PROCEDURE lazycat_extend_sys_filemap;
