-- Resolve the known duplicate sys_tenant.id=1 rows:
--   findaily.vn and lighttrading.pp.ua both had id=1.
-- Confirmed ownership: every row with tenant_id=1 belongs to findaily.vn.
-- Keep findaily.vn at id=1 and move only the duplicate lighttrading.pp.ua
-- tenant row to id=6. Do NOT rewrite tenant_id=1 rows: vault tokens are
-- encrypted with AAD "<tenant_id>:<service>", so changing tenant_id would
-- require re-encryption. Lighttrading has no separate tenant_id=1 rows under
-- this ownership, so its row can be moved without touching child data.
--
-- Idempotent: no-op when findaily.id=1 + lighttrading.id=6 already exist,
-- or when platform.internal.id=1 already exists. Safe to run before 03 on a
-- fresh/dev database (no sys_tenant or no duplicate id1).
BEGIN;

DO $$
DECLARE
  v_id1_count INT;
BEGIN
  IF to_regclass(current_schema() || '.sys_tenant') IS NULL THEN
    RAISE NOTICE '02-split-duplicate-tenant: sys_tenant not found; nothing to do';
    RETURN;
  END IF;

  SELECT count(*) INTO v_id1_count FROM sys_tenant WHERE id = 1;

  IF v_id1_count = 0 THEN
    RAISE NOTICE '02-split-duplicate-tenant: no id=1; nothing to do';
    RETURN;
  END IF;

  IF v_id1_count = 1 THEN
    IF EXISTS (SELECT 1 FROM sys_tenant WHERE id = 1 AND host = 'platform.internal')
       OR EXISTS (SELECT 1 FROM sys_tenant WHERE id = 1 AND host = 'findaily.vn'
                  AND EXISTS (SELECT 1 FROM sys_tenant WHERE id = 6 AND host = 'lighttrading.pp.ua')) THEN
      RAISE NOTICE '02-split-duplicate-tenant: duplicate already resolved; nothing to do';
      RETURN;
    END IF;
    RAISE EXCEPTION '02-split-duplicate-tenant: id=1 is occupied by % but duplicate findaily/lighttrading was not found',
      (SELECT host FROM sys_tenant WHERE id = 1);
  END IF;

  IF NOT EXISTS (SELECT 1 FROM sys_tenant WHERE id = 1 AND host = 'findaily.vn')
     OR NOT EXISTS (SELECT 1 FROM sys_tenant WHERE id = 1 AND host = 'lighttrading.pp.ua')
     OR EXISTS (SELECT 1 FROM sys_tenant WHERE id = 6) THEN
    RAISE EXCEPTION '02-split-duplicate-tenant: unexpected id=1 rows or id=6 already exists; inspect manually';
  END IF;

  -- Move only the duplicate lighttrading row. The findaily.id=1 row and all
  -- tenant_id=1 child rows remain untouched.
  UPDATE sys_tenant
  SET id = 6
  WHERE id = 1 AND host = 'lighttrading.pp.ua';

  IF EXISTS (SELECT 1 FROM sys_tenant WHERE id = 1 AND host = 'lighttrading.pp.ua') THEN
    RAISE EXCEPTION '02-split-duplicate-tenant: lighttrading row still has id=1';
  END IF;

  RAISE NOTICE '02-split-duplicate-tenant: moved lighttrading.pp.ua id=1 -> id=6; findaily.vn remains id=1 and tenant_id=1 data unchanged';
END $$;

COMMIT;