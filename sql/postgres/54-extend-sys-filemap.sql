-- Extend sys_filemap for exact-file rules and external redirects (Postgres).
-- Idempotent: safe to run against a DB that already has the new columns and
-- constraints, and also completes reconciliation for legacy production shape.
ALTER TABLE sys_filemap ADD COLUMN IF NOT EXISTS mode VARCHAR(16) NOT NULL DEFAULT 's3';
ALTER TABLE sys_filemap ADD COLUMN IF NOT EXISTS required_role_id BIGINT;

DO $$
DECLARE
  v_bad INT;
  v_dups INT;
BEGIN
  UPDATE sys_filemap SET mode = 's3' WHERE mode IS NULL;
  ALTER TABLE sys_filemap ALTER COLUMN mode SET DEFAULT 's3';
  ALTER TABLE sys_filemap ALTER COLUMN mode SET NOT NULL;

  SELECT count(*) INTO v_bad FROM sys_filemap WHERE tenant_id IS NULL;
  IF v_bad > 0 THEN
    RAISE EXCEPTION 'sys_filemap has % row(s) with NULL tenant_id; resolve them before SET NOT NULL', v_bad;
  END IF;
  SELECT count(*) INTO v_bad FROM sys_filemap WHERE src IS NULL OR dest IS NULL;
  IF v_bad > 0 THEN
    RAISE EXCEPTION 'sys_filemap has % row(s) with NULL src/dest; resolve them before SET NOT NULL', v_bad;
  END IF;

  ALTER TABLE sys_filemap ALTER COLUMN tenant_id SET NOT NULL;
  ALTER TABLE sys_filemap ALTER COLUMN src SET NOT NULL;
  ALTER TABLE sys_filemap ALTER COLUMN dest SET NOT NULL;

  -- Production legacy rows stored relative src paths ("a/b" instead of "/a/b").
  UPDATE sys_filemap SET src = '/' || src WHERE src NOT LIKE '/%';
  GET DIAGNOSTICS v_bad = ROW_COUNT;
  IF v_bad > 0 THEN
    RAISE NOTICE 'sys_filemap: normalized % legacy src value(s) with leading /', v_bad;
  END IF;

  SELECT count(*) INTO v_bad
  FROM sys_filemap
  WHERE src NOT LIKE '/%' OR src LIKE '%..%';
  IF v_bad > 0 THEN
    RAISE EXCEPTION 'sys_filemap has % row(s) with src outside /... or containing ..; fix before adding check', v_bad;
  END IF;
  SELECT count(*) INTO v_bad
  FROM sys_filemap
  WHERE mode NOT IN ('s3','redirect');
  IF v_bad > 0 THEN
    RAISE EXCEPTION 'sys_filemap has % row(s) with invalid mode; expected s3 or redirect', v_bad;
  END IF;
  SELECT count(*) INTO v_bad
  FROM sys_filemap
  WHERE src LIKE '%/' AND mode <> 's3';
  IF v_bad > 0 THEN
    RAISE EXCEPTION 'sys_filemap has % prefix rule(s) with mode <> s3; prefix rules must be s3', v_bad;
  END IF;
  SELECT count(*) INTO v_bad
  FROM sys_filemap
  WHERE mode = 'redirect' AND dest !~ '^https?://';
  IF v_bad > 0 THEN
    RAISE EXCEPTION 'sys_filemap has % redirect row(s) with non-http(s) dest', v_bad;
  END IF;
  SELECT count(*) INTO v_bad
  FROM sys_filemap f
  LEFT JOIN sys_role r ON r.id = f.required_role_id
  WHERE f.required_role_id IS NOT NULL AND r.id IS NULL;
  IF v_bad > 0 THEN
    RAISE EXCEPTION 'sys_filemap has % row(s) whose required_role_id does not exist in sys_role', v_bad;
  END IF;

  DELETE FROM sys_filemap a USING sys_filemap b
    WHERE a.tenant_id = b.tenant_id AND a.src = b.src AND a.id < b.id;
  GET DIAGNOSTICS v_dups = ROW_COUNT;
  IF v_dups > 0 THEN
    RAISE NOTICE 'sys_filemap: removed % duplicate row(s) on (tenant_id, src), kept highest id', v_dups;
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    JOIN pg_index i ON i.indexrelid = c.oid
    WHERE n.nspname = current_schema()
      AND c.relname IN ('uk_sys_filemap_tenant_src', 'uk_tenant_src')
      AND i.indisunique
  ) THEN
    ALTER TABLE sys_filemap ADD CONSTRAINT uk_sys_filemap_tenant_src UNIQUE (tenant_id, src);
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint c
    JOIN pg_class t ON t.oid = c.conrelid
    JOIN pg_namespace n ON n.oid = t.relnamespace
    WHERE n.nspname = current_schema() AND t.relname = 'sys_filemap'
      AND c.conname = 'fk_sys_filemap_role'
  ) THEN
    ALTER TABLE sys_filemap ADD CONSTRAINT fk_sys_filemap_role
      FOREIGN KEY (required_role_id) REFERENCES sys_role(id) ON DELETE SET NULL;
  END IF;
END $$;

ALTER TABLE sys_filemap DROP CONSTRAINT IF EXISTS ck_sys_filemap_src_prefix;
ALTER TABLE sys_filemap DROP CONSTRAINT IF EXISTS ck_sys_filemap_src;
ALTER TABLE sys_filemap DROP CONSTRAINT IF EXISTS ck_sys_filemap_mode;
ALTER TABLE sys_filemap DROP CONSTRAINT IF EXISTS ck_sys_filemap_prefix_s3;
ALTER TABLE sys_filemap DROP CONSTRAINT IF EXISTS ck_sys_filemap_redirect_url;

ALTER TABLE sys_filemap
  ADD CONSTRAINT ck_sys_filemap_src CHECK (src LIKE '/%' AND src NOT LIKE '%..%'),
  ADD CONSTRAINT ck_sys_filemap_mode CHECK (mode IN ('s3','redirect')),
  ADD CONSTRAINT ck_sys_filemap_prefix_s3 CHECK (src NOT LIKE '%/' OR mode = 's3'),
  ADD CONSTRAINT ck_sys_filemap_redirect_url CHECK (mode <> 'redirect' OR dest ~ '^https?://');
