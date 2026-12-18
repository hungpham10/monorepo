-- UI render documents (`docs/05 §3.15`, RG4) — MySQL mirror.

CREATE TABLE IF NOT EXISTS `sys_ui_screen` (
  `id`           BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
  `tenant_id`    BIGINT NOT NULL,
  `screen_key`   VARCHAR(64) NOT NULL,
  `route`        VARCHAR(255) NOT NULL,
  `doc`          JSON NOT NULL,
  `data_version` VARCHAR(64) NOT NULL,
  `active`       SMALLINT DEFAULT NULL,
  `created_at`   TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE KEY `uk_sys_ui_screen_ver` (`tenant_id`, `screen_key`, `data_version`),
  UNIQUE KEY `uk_sys_ui_screen_active` (`tenant_id`, `screen_key`, `active`),
  CONSTRAINT `ck_sys_ui_screen_active` CHECK (`active` IS NULL OR `active` = 1),
  CONSTRAINT `fk_sys_ui_screen_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS `sys_ui_meta` (
  `tenant_id`  BIGINT PRIMARY KEY,
  `ui_version` BIGINT NOT NULL DEFAULT 0,
  `updated_at` TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  CONSTRAINT `fk_sys_ui_meta_tenant` FOREIGN KEY (`tenant_id`) REFERENCES `sys_tenant`(`id`) ON DELETE CASCADE
);
