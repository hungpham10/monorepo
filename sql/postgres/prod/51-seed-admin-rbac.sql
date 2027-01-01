-- Production admin RBAC seed (no platform tenant).
--
-- This deployment is single-domain: tenant id 1 is findaily.vn and there is no
-- platform.internal row. The admin backend loads RBAC for PLATFORM_TENANT_ID=1,
-- so seed the same admin role/role maps that 49-init-platform-tenant.sql would
-- create, but without inserting a tenant row. This gives the internal admin/API
-- paths their permissions while keeping the "no platform tenant" decision.
--
-- Does not insert the admin OIDC: configure the real IdP/client separately (the
-- 49 placeholder Dex issuer is not production). Run after 03 so
-- sys_role/sys_role_map exist. Idempotent; never rewrites existing role/map rows.
BEGIN;

DO $$
DECLARE
  v_admin_id INT;
  v_wild_id INT;
BEGIN
  IF NOT EXISTS (SELECT 1 FROM sys_tenant WHERE id = 1 AND host = 'findaily.vn') THEN
    IF EXISTS (SELECT 1 FROM sys_tenant WHERE id = 1 AND host = 'platform.internal') THEN
      RAISE NOTICE '51-seed-admin-rbac: platform tenant already exists at id=1; 49 should have seeded RBAC; nothing to do';
      RETURN;
    END IF;
    RAISE EXCEPTION '51-seed-admin-rbac: refusing to seed RBAC because id=1 is not findaily.vn or platform.internal; inspect manually';
  END IF;

  SELECT id INTO v_admin_id FROM sys_role WHERE tenant_id = 1 AND name = 'admin' LIMIT 1;
  SELECT id INTO v_wild_id FROM sys_role WHERE tenant_id = 1 AND name = '*' LIMIT 1;

  IF v_admin_id IS NULL THEN
    INSERT INTO sys_role (id, tenant_id, name, parent_id, permissions)
    VALUES (1, 1, 'admin', NULL,
            '["tenant:read","tenant:write","file:read","file:write","token:read","token:write","rbac:manage","ops:rebuild","bundle:export","device:read","device:write"]'::jsonb)
    ON CONFLICT (id) DO NOTHING;
    SELECT id INTO v_admin_id FROM sys_role WHERE tenant_id = 1 AND name = 'admin' LIMIT 1;
  END IF;

  IF v_wild_id IS NULL THEN
    INSERT INTO sys_role (id, tenant_id, name, parent_id, permissions)
    VALUES (2, 1, '*', NULL, '[]'::jsonb)
    ON CONFLICT (id) DO NOTHING;
    SELECT id INTO v_wild_id FROM sys_role WHERE tenant_id = 1 AND name = '*' LIMIT 1;
  END IF;

  IF v_admin_id IS NULL OR v_wild_id IS NULL THEN
    RAISE EXCEPTION '51-seed-admin-rbac: could not resolve admin/* roles for tenant 1';
  END IF;

  INSERT INTO sys_role_map (id, tenant_id, oidc_claim, claim_value, role_id)
  SELECT 1, 1, 'roles', 'admin', v_admin_id
  WHERE NOT EXISTS (
    SELECT 1 FROM sys_role_map m
    WHERE m.tenant_id = 1 AND m.oidc_claim = 'roles' AND m.claim_value = 'admin'
  );

  INSERT INTO sys_role_map (id, tenant_id, oidc_claim, claim_value, role_id)
  SELECT 2, 1, 'roles', '*', v_wild_id
  WHERE NOT EXISTS (
    SELECT 1 FROM sys_role_map m
    WHERE m.tenant_id = 1 AND m.oidc_claim = 'roles' AND m.claim_value = '*'
  );
END $$;

COMMIT;

SELECT setval(pg_get_serial_sequence('sys_role', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role));
SELECT setval(pg_get_serial_sequence('sys_role_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_role_map));