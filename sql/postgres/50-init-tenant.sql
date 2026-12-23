-- Dev tenant seed (updated for Track A: platform tenant + RBAC + vault).
-- Master key (set via MASTER_KEY env in docker-compose.yml):
--   '0123456789abcdef0123456789abcdef' (32 ASCII bytes, dev only — INSECURE).
--
-- Encrypted blobs below were generated with the opsense CLI:
--   MASTER_KEY=0123456789abcdef0123456789abcdef \
--     opsense token encrypt "<plaintext>"
-- Each blob is `nonce(12) || ciphertext` (AES-256-GCM). Regenerate freely;
-- `opsense token decrypt <blob>` will verify against this master key.
--
-- Plaintext values:
--   id=1, service='dev-service'       → 'dev-service-placeholder-token!!'
--   id=2, service='dev-oidc-secret'   → 'opsense-dev-shared-secret-32-bytes-min!!!'

-- ============================================================
-- 1. Platform tenant (id=1) — for admin OIDC, vault, RBAC
-- ============================================================
INSERT INTO sys_tenant (host, id, brand, theme, active)
VALUES ('platform.internal', 1, 'Lazy Cat Platform', '{}'::jsonb, TRUE)
ON CONFLICT (host) DO NOTHING;

INSERT INTO sys_host_slug (host, slug)
VALUES ('platform.internal', 'platform')
ON CONFLICT (host, slug) DO NOTHING;

-- Platform admin role (no parent, full permissions)
INSERT INTO sys_role (id, tenant_id, name, parent_id, permissions)
VALUES (1, 1, 'admin', NULL, '["tenant:read","tenant:write","token:read","token:write","rbac:manage","ops:rebuild","bundle:export"]'::jsonb)
ON CONFLICT (tenant_id, name) DO NOTHING;

-- Platform default role (* fallback)
INSERT INTO sys_role (id, tenant_id, name, parent_id, permissions)
VALUES (2, 1, '*', NULL, '[]'::jsonb)
ON CONFLICT (tenant_id, name) DO NOTHING;

-- Platform role map: claim "roles" -> "admin" maps to admin role
INSERT INTO sys_role_map (id, tenant_id, oidc_claim, claim_value, role_id)
VALUES (1, 1, 'roles', 'admin', 1)
ON CONFLICT (tenant_id, oidc_claim, claim_value) DO NOTHING;

-- Platform default role map: claim "roles" -> "*" maps to default role
INSERT INTO sys_role_map (id, tenant_id, oidc_claim, claim_value, role_id)
VALUES (2, 1, 'roles', '*', 2)
ON CONFLICT (tenant_id, oidc_claim, claim_value) DO NOTHING;

-- Platform admin OIDC (name 'admin', dev fallback to env if missing)
INSERT INTO sys_oidc (id, tenant_id, name, jwt_mode, oidc_issuer, oidc_jwks_url, oidc_client_id, oidc_expected_alg)
VALUES (1, 1, 'admin', 'jwks', 'http://localhost:5556/dex', 'http://opsense-dex:5556/dex/keys', 'lazycat-admin', 'RS256')
ON CONFLICT (tenant_id, name) DO NOTHING;

-- Vault key version placeholder (dev master key hash)
INSERT INTO sys_key_version (id, key_hash, state)
VALUES (1, 'dev-master-key-hash-placeholder', 'active')
ON CONFLICT (key_hash) DO NOTHING;

-- Advance sequences for explicit-id inserts above
SELECT setval(pg_get_serial_sequence('sys_role', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role));
SELECT setval(pg_get_serial_sequence('sys_role_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role_map));
SELECT setval(pg_get_serial_sequence('sys_oidc', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_oidc));
SELECT setval(pg_get_serial_sequence('sys_key_version', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_key_version));

-- ============================================================
-- 2. Dev site tenant (id=2) — petverse on petverse.local
-- (findaily.local dành cho findaily — xem 52-seed-findaily.sql)
-- ============================================================
INSERT INTO sys_tenant (host, id, brand, theme, active)
VALUES ('petverse.local', 2, 'Lazy Cat Petverse', '{"--lc-primary": "#F97316"}'::jsonb, TRUE)
ON CONFLICT (host) DO NOTHING;

INSERT INTO sys_host_slug (host, slug)
VALUES ('petverse.local', 'petverse')
ON CONFLICT (host, slug) DO NOTHING;

-- Image filemap: same-origin `/img/products/<key>` → private S3 prefix.
INSERT INTO sys_filemap (tenant_id, src, dest)
VALUES (2, '/products/', 'petverse/catalog/')
ON CONFLICT (tenant_id, src) DO NOTHING;

-- Dev site OIDC (Dex integration test)
INSERT INTO sys_oidc (id, tenant_id, name, jwt_mode, oidc_issuer, oidc_jwks_url, oidc_client_id, oidc_expected_alg)
VALUES (2, 2, 'default', 'jwks', 'http://localhost:5556/dex',
        'http://opsense-dex:5556/dex/keys',
        'opsense-test', 'RS256')
ON CONFLICT (tenant_id, name) DO NOTHING;

-- Token 1: dev-service (placeholder, tenant=2)
INSERT INTO sys_token_map (id, tenant_id, service, token)
VALUES (1, 2, 'dev-service',
        '\x6247bda500ff5305e751beae07294cceea697ecdd04e142fe4b9f39c4cdaac89ebb07881e188b65b775e1869ecd92b56dce0871f698fda5c245501')
ON CONFLICT (tenant_id, service) DO NOTHING;

-- Token 2: dev-oidc-secret for platform tenant (tenant=1, oidc_client_secret=2)
INSERT INTO sys_token_map (id, tenant_id, service, token)
VALUES (2, 1, 'dev-oidc-secret',
        '\x3422f5aa4c2612539d15080952aceeb2e92da72297f4cc57b13b5d754e986a87a32b69a14543bd7c27e39a29daedea7dff964194c64b48387a9eaa8ec13007881b072b1eff')
ON CONFLICT (tenant_id, service) DO NOTHING;

-- Token 3: dev-oidc-secret for dev tenant (tenant=2, oidc_client_secret=3)
INSERT INTO sys_token_map (id, tenant_id, service, token)
VALUES (3, 2, 'dev-oidc-secret',
        '\x3422f5aa4c2612539d15080952aceeb2e92da72297f4cc57b13b5d754e986a87a32b69a14543bd7c27e39a29daedea7dff964194c64b48387a9eaa8ec13007881b072b1eff')
ON CONFLICT (tenant_id, service) DO NOTHING;

-- Link platform OIDC client_secret to token_map id=2
UPDATE sys_oidc SET oidc_client_secret = 2 WHERE id = 1;

-- Link dev OIDC client_secret to token_map id=3
UPDATE sys_oidc SET oidc_client_secret = 3 WHERE id = 2;

-- Advance token_map sequence
SELECT setval(pg_get_serial_sequence('sys_token_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_token_map));

-- ============================================================
-- 3. petverse.vn tenant (id=3) — production host (inactive by default)
-- ============================================================
INSERT INTO sys_tenant (host, id, brand, theme, active)
VALUES ('petverse.vn', 3, 'Lazy Cat Petverse', '{"--lc-primary": "#F97316"}'::jsonb, FALSE)
ON CONFLICT (host) DO NOTHING;

INSERT INTO sys_host_slug (host, slug)
VALUES ('petverse.vn', 'petverse')
ON CONFLICT (host, slug) DO NOTHING;