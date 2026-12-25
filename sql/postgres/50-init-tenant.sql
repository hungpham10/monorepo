-- Dev tenant/site seed (Track A: petverse.local/petverse.vn + dev tokens + dev marker).
-- Run after 49-init-platform-tenant.sql (platform tenant/roles/OIDC) and 03.
-- This file is intentionally dev-only: on a database that already has production
-- hosts it skips everything and does not insert the dev marker (which also gates
-- 51/52/53). 50 no longer seeds the platform tenant; use 49 for that.
--
-- Production-safe: tenant rows/dependent seeds are inserted only for the expected
-- host/id pairs; existing tenants/OIDC secrets are never rewritten.

-- ============================================================
-- 1. Seed dev tenants/tokens (skip id/host collisions)
-- ============================================================
DO $seed$
DECLARE
  v_platform BOOLEAN;
  v_petverse BOOLEAN;
  v_petverse_vn BOOLEAN;
  v_prod_hosts BOOLEAN;
  v_conflict TEXT;
BEGIN
  -- Make identity sequences catch up before natural-key inserts. Legacy
  -- sys_token_map may have ids inserted manually while its sequence is behind.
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

  SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'platform.internal' AND id = 1)
    INTO v_platform;
  SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'petverse.local' AND id = 2)
    INTO v_petverse;

  -- If production hosts are present, this is not a dev database: skip all dev
  -- fixtures so a manual top-level run cannot inject petverse/findaily/sample
  -- prices into production.
  SELECT EXISTS (
    SELECT 1 FROM sys_tenant
    WHERE host IN ('findaily.vn', 'lighttrading.pp.ua', 'lazycatpetshop.pp.ua')
  ) INTO v_prod_hosts;

  IF v_prod_hosts THEN
    RAISE NOTICE '50-init-tenant: production hosts present; skipping dev tenant/token seed';
    RETURN;
  END IF;

  -- Seed the dev petverse tenant if its id/host slot is free. petverse.vn is
  -- only created after this tenant exists.
  IF NOT v_petverse THEN
    INSERT INTO sys_tenant (host, id, brand, theme, active, static_cache_ttl_secs)
    VALUES ('petverse.local', 2, 'Lazy Cat Petverse', '{"--lc-primary": "#F97316"}'::jsonb, TRUE, 86400)
    ON CONFLICT DO NOTHING;
  END IF;

  SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'petverse.local' AND id = 2)
    INTO v_petverse;

  IF v_petverse THEN
    INSERT INTO sys_tenant (host, id, brand, theme, active, static_cache_ttl_secs)
    VALUES ('petverse.vn', 3, 'Lazy Cat Petverse', '{"--lc-primary": "#F97316"}'::jsonb, FALSE, 86400)
    ON CONFLICT DO NOTHING;
  END IF;

  SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'petverse.vn' AND id = 3)
    INTO v_petverse_vn;

  -- ============================================================
  -- 2. Dev site tenant (id=2) — petverse on petverse.local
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

    -- Dev marker (also gates 51/52/53; never written to production).
    INSERT INTO sys_key_version (id, key_hash, state)
    VALUES (1, 'dev-master-key-hash-placeholder', 'active')
    ON CONFLICT DO NOTHING;
  ELSE
    RAISE NOTICE '50-init-tenant: petverse.local id=2 is occupied; skipping dev tenant seed';
  END IF;

  -- ============================================================
  -- 3. petverse.vn tenant (id=3) — example host (inactive by default)
  -- ============================================================
  IF v_petverse_vn THEN
    INSERT INTO sys_host_slug (host, slug)
    VALUES ('petverse.vn', 'petverse')
    ON CONFLICT DO NOTHING;
  END IF;

  -- ============================================================
  -- 4. Dev tokens (natural keys; identity assigns free ids)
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
    -- Token: dev-oidc-secret for platform tenant (tenant=1), used by 49's
    -- placeholder admin OIDC in dev. Production configures the real secret.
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
SELECT setval(pg_get_serial_sequence('sys_token_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_token_map));
SELECT setval(pg_get_serial_sequence('sys_oidc', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_oidc));
SELECT setval(pg_get_serial_sequence('sys_key_version', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_key_version));
