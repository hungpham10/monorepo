-- Remove the old UAT tenant lighttrading.pp.ua.
--
-- Known production state: findaily.vn and lighttrading.pp.ua both had id=1.
-- Confirmed ownership: every row with tenant_id=1 belongs to findaily.vn.
-- Keep findaily.vn at id=1 and delete only the lighttrading.pp.ua tenant row.
-- Do NOT rewrite tenant_id=1 rows: vault tokens are encrypted with AAD
-- "<tenant_id>:<service>", so changing tenant_id would require re-encryption.
--
-- Idempotent: no-op if lighttrading.pp.ua is already gone. Safe to run before
-- 03 on a fresh/dev database (no sys_tenant or no lighttrading row).
BEGIN;

DO $$
DECLARE
  v_id1_count INT;
  v_findaily_id1 INT;
BEGIN
  IF to_regclass(current_schema() || '.sys_tenant') IS NULL THEN
    RAISE NOTICE '02-remove-old-uat-tenant: sys_tenant not found; nothing to do';
    RETURN;
  END IF;

  SELECT count(*) INTO v_findaily_id1
  FROM sys_tenant WHERE id = 1 AND host = 'findaily.vn';

  IF NOT EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'lighttrading.pp.ua') THEN
    RAISE NOTICE '02-remove-old-uat-tenant: lighttrading.pp.ua already absent; nothing to do';
    RETURN;
  END IF;

  IF v_findaily_id1 = 0 THEN
    RAISE EXCEPTION '02-remove-old-uat-tenant: refusing to remove lighttrading.pp.ua because findaily.vn id=1 is missing; tenant_id=1 data would be orphaned';
  END IF;

  SELECT count(*) INTO v_id1_count FROM sys_tenant WHERE id = 1;
  IF v_id1_count > 2 THEN
    RAISE EXCEPTION '02-remove-old-uat-tenant: unexpected extra id=1 rows; inspect manually';
  END IF;

  -- Delete only the old UAT tenant row. findaily.vn id=1 remains and all
  -- tenant_id=1 child rows stay with findaily.
  DELETE FROM sys_tenant WHERE host = 'lighttrading.pp.ua';

  IF EXISTS (SELECT 1 FROM sys_tenant WHERE host = 'lighttrading.pp.ua') THEN
    RAISE EXCEPTION '02-remove-old-uat-tenant: lighttrading.pp.ua still present after delete';
  END IF;

  RAISE NOTICE '02-remove-old-uat-tenant: removed lighttrading.pp.ua; findaily.vn remains id=1 and tenant_id=1 data unchanged';
END $$;

COMMIT;