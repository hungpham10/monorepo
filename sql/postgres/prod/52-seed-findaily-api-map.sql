-- Production-only seed: ensure the findaily.vn `sys_api_map` row used by
-- SimpleFX WS→SSE exists (and gets the stream config once). This is the only
-- row new mono code needs beyond the legacy registry; all other endpoints
-- (exchange rate, symbol lists, IP lookup) are left untouched so an existing
-- production config is never overwritten.
--
-- Run with APP_ENV=prod via scripts/release.sh, or explicitly:
--   psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f sql/postgres/prod/52-seed-findaily-api-map.sql
BEGIN;

DO $$
DECLARE
  v_tenant_id BIGINT;
  v_api_id BIGINT;
BEGIN
  SELECT id INTO v_tenant_id
  FROM sys_tenant
  WHERE host = 'findaily.vn' AND active
  LIMIT 1;

  IF v_tenant_id IS NULL THEN
    RAISE EXCEPTION '52-seed-findaily-api-map: no active sys_tenant row with host findaily.vn; refusing to seed';
  END IF;

  INSERT INTO sys_api_map (tenant_id, mode, name, url, parser, stream)
  VALUES (
    v_tenant_id,
    4,
    'simplefx-xauusd-quotes',
    'wss://web-quotes-core.simplefx.com/websocket/quotes',
    '[{"Match": "d"}, "Iter"]'::jsonb,
    '{"send":[
      {"p":"/lastprices/list","i":1,"d":["{}"]},
      {"p":"/subscribe/addList","i":2,"d":["{}"]}
    ]}'::jsonb
  )
  ON CONFLICT (tenant_id, name, mode) DO UPDATE
  SET url = COALESCE(NULLIF(sys_api_map.url, ''), EXCLUDED.url),
      parser = CASE
        WHEN sys_api_map.parser = '[]'::jsonb THEN EXCLUDED.parser
        ELSE sys_api_map.parser
      END,
      stream = COALESCE(sys_api_map.stream, EXCLUDED.stream)
  RETURNING id INTO v_api_id;

  RAISE NOTICE '52-seed-findaily-api-map: tenant=% simplefx row id=%',
    v_tenant_id, v_api_id;

  -- The optional "locate me" button reads this row. Production may have had it
  -- only on the old UAT tenant; recreate it for findaily.vn if it is gone.
  INSERT INTO sys_api_map (tenant_id, mode, name, url, parser)
  VALUES (
    v_tenant_id,
    4,
    'get-region-of-specific-ip',
    'http://ip-api.com/json/:0',
    '[{"Match": "regionName"}]'::jsonb
  )
  ON CONFLICT (tenant_id, name, mode) DO UPDATE
  SET url = COALESCE(NULLIF(sys_api_map.url, ''), EXCLUDED.url),
      parser = CASE
        WHEN sys_api_map.parser = '[]'::jsonb THEN EXCLUDED.parser
        ELSE sys_api_map.parser
      END;

  RAISE NOTICE '52-seed-findaily-api-map: tenant=% region row ready', v_tenant_id;
END $$;

COMMIT;

-- The row above may be inserted with an explicit name; keep the sequence ahead.
SELECT setval(pg_get_serial_sequence('sys_api_map', 'id'),
              COALESCE(MAX(id), 1))
FROM sys_api_map;