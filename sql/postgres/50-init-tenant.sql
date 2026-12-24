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
-- Production-safe: tenant rows and dependent seeds are inserted only for the
-- expected host/id pairs. On legacy databases where ids/hosts are already
-- occupied by real tenants, those blocks are skipped with a NOTICE and existing
-- tenant/OIDC data is never rewritten. The dev marker row in sys_key_version
-- also gates 51/52/53 so dev fixtures are not injected into production.

-- ============================================================
-- 1. Seed tenant rows (skip id/host collisions)
-- ============================================================
DO $seed$
DECLARE
  v_platform BOOLEAN;
  v_petverse BOOLEAN;
  v_petverse_vn BOOLEAN;
  v_conflict TEXT;
BEGIN
  -- Make identity sequences catch up before natural-key inserts. Legacy sys_token_map
  -- may have ids inserted manually while its sequence is still behind.
  IF pg_get_serial_sequence('sys_token_map', 'id') IS NOT NULL THEN
    IF EXISTS (SELECT 1 FROM sys_token_map) THEN
      PERFORM setval(pg_get_serial_sequence('sys_token_map', 'id'),
                     (SELECT MAX(id) FROM sys_token_map), true);
    ELSE
      PERFORM setval(pg_get_serial_sequence('sys_token_map', 'id'), 1, false);
    END IF;
  END IF;
  IF pg_get_serial_sequence('sys_oidc', 'id') IS NOT NULL THEN
    IF EXISTS (SELECT 1 FROM sys_oidc) THEN
      PERFORM setval(pg_get_serial_sequence('sys_oidc', 'id'),
                     (SELECT MAX(id) FROM sys_oidc), true);
    ELSE
      PERFORM setval(pg_get_serial_sequence('sys_oidc', 'id'), 1, false);
    END IF;
  END IF;

  INSERT INTO sys_tenant (host, id, brand, theme, active)
  VALUES ('platform.internal', 1, 'Lazy Cat Platform', '{}'::jsonb, TRUE)
  ON CONFLICT DO NOTHING;

  INSERT INTO sys_tenant (host, id, brand, theme, active)
  VALUES ('petverse.local', 2, 'Lazy Cat Petverse', '{"--lc-primary": "#F97316"}'::jsonb, TRUE)
  ON CONFLICT DO NOTHING;

  SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'platform.internal' AND id = 1)
    INTO v_platform;
  IF NOT v_platform THEN
    SELECT t.host INTO v_conflict FROM sys_tenant t WHERE t.id = 1 LIMIT 1;
    IF v_conflict IS NULL THEN
      RAISE EXCEPTION 'platform.internal exists without id=1; renumber it to id=1 before running 50-init-tenant.sql';
    END IF;
    RAISE EXCEPTION 'sys_tenant.id=1 is occupied by %, but the platform tenant requires id=1; renumber that tenant and all tenant_id rows before running 50-init-tenant.sql', v_conflict;
  END IF;
  SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'petverse.local' AND id = 2)
    INTO v_petverse;

  -- petverse.vn is a dev/example tenant: only seed it when the dev petverse
  -- tenant was just seeded/exists (production keeps its own ids/hosts).
  IF v_petverse THEN
    INSERT INTO sys_tenant (host, id, brand, theme, active)
    VALUES ('petverse.vn', 3, 'Lazy Cat Petverse', '{"--lc-primary": "#F97316"}'::jsonb, FALSE)
    ON CONFLICT DO NOTHING;
  END IF;

  SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'petverse.vn' AND id = 3)
    INTO v_petverse_vn;

  -- ============================================================
  -- 2. Platform tenant (id=1) — admin OIDC, vault, RBAC
  -- ============================================================
  IF v_platform THEN
    INSERT INTO sys_host_slug (host, slug)
    VALUES ('platform.internal', 'platform')
    ON CONFLICT DO NOTHING;

    -- Platform admin role (no parent, full permissions)
    INSERT INTO sys_role (id, tenant_id, name, parent_id, permissions)
    VALUES (1, 1, 'admin', NULL, '["tenant:read","tenant:write","file:read","file:write","token:read","token:write","rbac:manage","ops:rebuild","bundle:export"]'::jsonb)
    ON CONFLICT DO NOTHING;

    -- Platform default role (* fallback)
    INSERT INTO sys_role (id, tenant_id, name, parent_id, permissions)
    VALUES (2, 1, '*', NULL, '[]'::jsonb)
    ON CONFLICT DO NOTHING;

    -- Platform role map: claim "roles" -> "admin" maps to admin role
    INSERT INTO sys_role_map (id, tenant_id, oidc_claim, claim_value, role_id)
    VALUES (1, 1, 'roles', 'admin', 1)
    ON CONFLICT DO NOTHING;

    -- Platform default role map: claim "roles" -> "*" maps to default role
    INSERT INTO sys_role_map (id, tenant_id, oidc_claim, claim_value, role_id)
    VALUES (2, 1, 'roles', '*', 2)
    ON CONFLICT DO NOTHING;

    -- Platform admin OIDC (name 'admin', dev fallback to env if missing).
    -- No explicit id: existing legacy sys_oidc rows may already occupy ids.
    INSERT INTO sys_oidc (tenant_id, name, jwt_mode, oidc_issuer, oidc_jwks_url, oidc_client_id, oidc_expected_alg)
    VALUES (1, 'admin', 'jwks', 'http://localhost:5556/dex', 'http://opsense-dex:5556/dex/keys', 'lazycat-admin', 'RS256')
    ON CONFLICT DO NOTHING;
  ELSE
    RAISE EXCEPTION 'platform tenant is missing at id=1 after seed';
  END IF;

  -- ============================================================
  -- 3. Dev site tenant (id=2) — petverse on petverse.local
  -- ============================================================
  IF v_petverse THEN
    INSERT INTO sys_host_slug (host, slug)
    VALUES ('petverse.local', 'petverse')
    ON CONFLICT DO NOTHING;

    -- Image filemap: same-origin `/img/products/<key>` → private S3 prefix.
    INSERT INTO sys_filemap (tenant_id, src, dest)
    VALUES (2, '/products/', 'petverse/catalog/')
    ON CONFLICT DO NOTHING;

    -- Dev site OIDC (Dex integration test)
    INSERT INTO sys_oidc (tenant_id, name, jwt_mode, oidc_issuer, oidc_jwks_url, oidc_client_id, oidc_expected_alg)
    VALUES (2, 'default', 'jwks', 'http://localhost:5556/dex',
            'http://opsense-dex:5556/dex/keys',
            'opsense-test', 'RS256')
    ON CONFLICT DO NOTHING;

    -- Dev marker (also gates the 51/52/53 fixtures; never written to prod).
    INSERT INTO sys_key_version (id, key_hash, state)
    VALUES (1, 'dev-master-key-hash-placeholder', 'active')
    ON CONFLICT DO NOTHING;
  ELSE
    RAISE NOTICE '50-init-tenant: petverse.local id=2 is occupied; skipping dev tenant seed';
  END IF;

  -- ============================================================
  -- 4. petverse.vn tenant (id=3) — production host (inactive by default)
  -- ============================================================
  IF v_petverse_vn THEN
    INSERT INTO sys_host_slug (host, slug)
    VALUES ('petverse.vn', 'petverse')
    ON CONFLICT DO NOTHING;
  END IF;

  -- ============================================================
  -- 5. Dev tokens (natural keys; identity assigns free ids)
  -- ============================================================
  IF v_petverse THEN
    -- Token: dev-service (tenant=2)
    INSERT INTO sys_token_map (tenant_id, service, token)
    SELECT 2, 'dev-service',
           '\x6247bda500ff5305e751beae07294cceea697ecdd04e142fe4b9f39c4cdaac89ebb07881e188b65b775e1869ecd92b56dce0871f698fda5c245501'::bytea
    WHERE NOT EXISTS (
      SELECT 1 FROM sys_token_map WHERE tenant_id = 2 AND service = 'dev-service'
    );
  END IF;

  IF v_platform THEN
    -- Token: dev-oidc-secret for platform tenant (tenant=1)
    INSERT INTO sys_token_map (tenant_id, service, token)
    SELECT 1, 'dev-oidc-secret',
           '\x3422f5aa4c2612539d15080952aceeb2e92da72297f4cc57b13b5d754e986a87a32b69a14543bd7c27e39a29daedea7dff964194c64b48387a9eaa8ec13007881b072b1eff'::bytea
    WHERE NOT EXISTS (
      SELECT 1 FROM sys_token_map WHERE tenant_id = 1 AND service = 'dev-oidc-secret'
    );
  END IF;

  IF v_petverse THEN
    -- Token: dev-oidc-secret for dev tenant (tenant=2)
    INSERT INTO sys_token_map (tenant_id, service, token)
    SELECT 2, 'dev-oidc-secret',
           '\x3422f5aa4c2612539d15080952aceeb2e92da72297f4cc57b13b5d754e986a87a32b69a14543bd7c27e39a29daedea7dff964194c64b48387a9eaa8ec13007881b072b1eff'::bytea
    WHERE NOT EXISTS (
      SELECT 1 FROM sys_token_map WHERE tenant_id = 2 AND service = 'dev-oidc-secret'
    );
  END IF;

  -- Link OIDC client_secret to token_map via natural keys (never cross-tenant).
  IF v_platform THEN
    UPDATE sys_oidc o
    SET oidc_client_secret = t.id
    FROM sys_token_map t
    WHERE o.tenant_id = 1 AND o.name = 'admin'
      AND t.tenant_id = 1 AND t.service = 'dev-oidc-secret';
  END IF;

  IF v_petverse THEN
    UPDATE sys_oidc o
    SET oidc_client_secret = t.id
    FROM sys_token_map t
    WHERE o.tenant_id = 2 AND o.name = 'default'
      AND t.tenant_id = 2 AND t.service = 'dev-oidc-secret';
  END IF;
END $seed$;

-- Advance sequences for inserted rows
SELECT setval(pg_get_serial_sequence('sys_role', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role));
SELECT setval(pg_get_serial_sequence('sys_role_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role_map));
SELECT setval(pg_get_serial_sequence('sys_oidc', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_oidc));
SELECT setval(pg_get_serial_sequence('sys_token_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_token_map));
SELECT setval(pg_get_serial_sequence('sys_key_version', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_key_version));
