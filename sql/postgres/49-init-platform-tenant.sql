-- Platform tenant seed (id=1, host=platform.internal) for all environments.
-- Run after 03-create-tables-of-sys.sql (so sys_tenant/sys_oidc/sys_role/
-- sys_role_map exist and sys_tenant.id is unique) and before 50–53.
--
-- This is the production-safe platform half of the old 50-init-tenant.sql.
-- Dev site tenants/tokens and the dev marker stay in 50-init-tenant.sql.
-- Idempotent. Fails fast if id=1 is occupied by a non-platform tenant or if
-- platform.internal exists without id=1; never rewrites an existing tenant's
-- OIDC/role rows.
DO $seed$
DECLARE
  v_platform BOOLEAN;
  v_conflict TEXT;
BEGIN
  IF EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'platform.internal' AND id = 1) THEN
    v_platform := TRUE;
  ELSE
    SELECT t.host INTO v_conflict FROM sys_tenant t WHERE t.id = 1 LIMIT 1;
    IF v_conflict IS NULL THEN
      IF EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'platform.internal') THEN
        RAISE EXCEPTION 'platform.internal exists without id=1; renumber it to id=1 before running 49-init-platform-tenant.sql';
      END IF;
      INSERT INTO sys_tenant (host, id, brand, theme, active)
      VALUES ('platform.internal', 1, 'Lazy Cat Platform', '{}'::jsonb, TRUE)
      ON CONFLICT DO NOTHING;
    ELSE
      RAISE EXCEPTION 'sys_tenant.id=1 is occupied by %, but the platform tenant requires id=1; renumber that tenant and all tenant_id rows before running 49-init-platform-tenant.sql', v_conflict;
    END IF;
    SELECT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'platform.internal' AND id = 1)
      INTO v_platform;
  END IF;

  IF NOT v_platform THEN
    RAISE EXCEPTION 'platform tenant is missing at id=1 after seed';
  END IF;

  INSERT INTO sys_host_slug (host, slug)
  VALUES ('platform.internal', 'platform')
  ON CONFLICT DO NOTHING;

  -- Platform admin role (no parent, full permissions) and default (* fallback).
  INSERT INTO sys_role (id, tenant_id, name, parent_id, permissions)
  VALUES
    (1, 1, 'admin', NULL, '["tenant:read","tenant:write","file:read","file:write","token:read","token:write","rbac:manage","ops:rebuild","bundle:export","device:read","device:write"]'::jsonb),
    (2, 1, '*', NULL, '[]'::jsonb)
  ON CONFLICT DO NOTHING;

  -- Platform role maps: "roles" -> "admin" and "roles" -> "*".
  INSERT INTO sys_role_map (id, tenant_id, oidc_claim, claim_value, role_id)
  VALUES
    (1, 1, 'roles', 'admin', 1),
    (2, 1, 'roles', '*', 2)
  ON CONFLICT DO NOTHING;

  -- Platform admin OIDC (name 'admin'). No explicit id: legacy sys_oidc rows
  -- may already occupy ids. Replace this default with the real IdP via the
  -- admin API/env for production.
  INSERT INTO sys_oidc (tenant_id, name, jwt_mode, oidc_issuer, oidc_jwks_url, oidc_client_id, oidc_expected_alg)
  VALUES (1, 'admin', 'jwks', 'http://localhost:5556/dex', 'http://opsense-dex:5556/dex/keys', 'lazycat-admin', 'RS256')
  ON CONFLICT DO NOTHING;
END $seed$;

SELECT setval(pg_get_serial_sequence('sys_role', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role));
SELECT setval(pg_get_serial_sequence('sys_role_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role_map));
SELECT setval(pg_get_serial_sequence('sys_oidc', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_oidc));
