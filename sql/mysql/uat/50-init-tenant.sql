-- UAT tenant seed (MySQL).
INSERT IGNORE INTO sys_tenant (host, id, jwt_mode)
VALUES ('uat.opsense.internal', 2, NULL);

INSERT IGNORE INTO sys_host_slug (host, slug)
VALUES ('uat.opsense.internal', 'uat');

INSERT IGNORE INTO sys_token_map (id, tenant_id, service, token)
VALUES (2, 2, 'uat-service', X'00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000');
