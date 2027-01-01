-- Device key auth (MySQL mirror of sql/postgres/57-create-sys-device-auth.sql).

CREATE TABLE IF NOT EXISTS `sys_device` (
  `id` VARCHAR(64) PRIMARY KEY,
  `tenant_id` BIGINT NOT NULL,
  `name` VARCHAR(200) NOT NULL,
  `status` VARCHAR(16) NOT NULL DEFAULT 'active',
  `scopes` JSON NOT NULL DEFAULT ('[]'),
  `approved_by` VARCHAR(255) DEFAULT NULL,
  `current_key_version` INT NOT NULL DEFAULT 0,
  `ttl_secs` BIGINT DEFAULT NULL,
  `refresh_before_secs` BIGINT DEFAULT NULL,
  `overlap_secs` BIGINT DEFAULT NULL,
  `refresh_at` TIMESTAMP NULL DEFAULT NULL,
  `expires_at` TIMESTAMP NULL DEFAULT NULL,
  `last_used_at` TIMESTAMP NULL DEFAULT NULL,
  `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  KEY `idx_sys_device_tenant` (`tenant_id`, `status`)
);

CREATE TABLE IF NOT EXISTS `sys_device_key` (
  `id` BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
  `device_id` VARCHAR(64) NOT NULL,
  `version` INT NOT NULL,
  `client_sign_pub` VARBINARY(32) NOT NULL,
  `client_enc_pub` VARBINARY(32) NOT NULL,
  `server_sign_pub` VARBINARY(32) NOT NULL,
  `server_enc_pub` VARBINARY(32) NOT NULL,
  `server_sign_priv_enc` VARBINARY(256) NOT NULL,
  `server_enc_priv_enc` VARBINARY(256) NOT NULL,
  `status` VARCHAR(16) NOT NULL DEFAULT 'active',
  `not_before` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `expires_at` TIMESTAMP NOT NULL,
  `overlap_until` TIMESTAMP NULL DEFAULT NULL,
  `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  UNIQUE KEY `uq_sys_device_key_version` (`device_id`, `version`),
  KEY `idx_sys_device_key_status` (`device_id`, `status`)
);

CREATE TABLE IF NOT EXISTS `sys_device_pair` (
  `id` VARCHAR(64) PRIMARY KEY,
  `device_code_hash` VARCHAR(64) NOT NULL,
  `user_code` VARCHAR(32) NOT NULL,
  `device_name` VARCHAR(200) NOT NULL,
  `client_sign_pub` VARBINARY(32) NOT NULL,
  `client_enc_pub` VARBINARY(32) NOT NULL,
  `server_sign_pub` VARBINARY(32) NOT NULL,
  `server_enc_pub` VARBINARY(32) NOT NULL,
  `server_sign_priv_enc` VARBINARY(256) NOT NULL,
  `server_enc_priv_enc` VARBINARY(256) NOT NULL,
  `status` VARCHAR(16) NOT NULL DEFAULT 'pending',
  `tenant_id` BIGINT DEFAULT NULL,
  `scopes` JSON NOT NULL DEFAULT ('[]'),
  `ttl_secs` BIGINT DEFAULT NULL,
  `refresh_before_secs` BIGINT DEFAULT NULL,
  `overlap_secs` BIGINT DEFAULT NULL,
  `approved_by` VARCHAR(255) DEFAULT NULL,
  `approved_at` TIMESTAMP NULL DEFAULT NULL,
  `expires_at` TIMESTAMP NOT NULL,
  `consumed_at` TIMESTAMP NULL DEFAULT NULL,
  `created_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `updated_at` TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  UNIQUE KEY `uq_sys_device_pair_device_code` (`device_code_hash`),
  UNIQUE KEY `uq_sys_device_pair_user_code` (`user_code`),
  KEY `idx_sys_device_pair_expires` (`expires_at`)
);

CREATE TABLE IF NOT EXISTS `sys_device_nonce` (
  `device_id` VARCHAR(64) NOT NULL,
  `nonce` VARCHAR(128) NOT NULL,
  `expires_at` TIMESTAMP NOT NULL,
  PRIMARY KEY (`device_id`, `nonce`),
  KEY `idx_sys_device_nonce_expires` (`expires_at`),
  CONSTRAINT `fk_sys_device_nonce_device` FOREIGN KEY (`device_id`) REFERENCES `sys_device` (`id`) ON DELETE CASCADE
);
