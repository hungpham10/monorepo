-- Prod tenant seed (MySQL).
INSERT IGNORE INTO sys_tenant (host, id, jwt_mode)
VALUES ('opsense.example.com', 3, NULL);

INSERT IGNORE INTO sys_host_slug (host, slug)
VALUES ('opsense.example.com', 'opsense');

INSERT IGNORE INTO sys_token_map (id, tenant_id, service, token)
VALUES (3, 3, 'prod-service', X'00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000');
