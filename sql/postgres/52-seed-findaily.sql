-- Findaily tenant (id=4) + investing seed, port từ algorithm/sql/postgres/{05,04}.
-- Chạy sau 50-init-tenant.sql (cần sys_tenant/sys_host_slug/sys_sitemap/sys_api_map).
-- Theme tokens theo ../algorithm/DESIGN.md (--lc-primary = findaily.vn/Allports #0069A8).

-- Dev fixtures only: 50 writes this placeholder when it seeds petverse.local.
SELECT EXISTS (
  SELECT 1 FROM sys_key_version
  WHERE id = 1 AND key_hash = 'dev-master-key-hash-placeholder'
)::text AS seed_dev \gset
\if :seed_dev

INSERT INTO sys_tenant (host, id, brand, theme, active, static_cache_ttl_secs)
VALUES ('findaily.local', 4, 'Findaily', '{"--lc-primary": "#0069A8", "--lc-accent": "#155DFC"}'::jsonb, TRUE, 1800)
ON CONFLICT DO NOTHING;

INSERT INTO sys_host_slug (host, slug)
VALUES ('findaily.local', 'findaily')
ON CONFLICT DO NOTHING;

-- Sitemap public cho các page investing (xem endpoint /sitemap.xml ở Astro SSR).
-- `/gia-vang-the-gioi` và `/lai-suat` tạm gỡ cùng route (page đã xoá), bật
-- lại khi có page.
INSERT INTO sys_sitemap (tenant_id, loc, freq, priority, hidden)
VALUES
  (4, '/', 'daily', 1.0, FALSE),
  (4, '/gia-vang', 'hourly', 0.9, FALSE)
ON CONFLICT DO NOTHING;


-- ===== ohcl_brokers/products/resolutions/limitations/symbols (algo 05) =====
-- =========================================================================
-- 1. INSERT CHO BẢNG: ohcl_brokers
-- =========================================================================
INSERT INTO ohcl_brokers (id, name, alias) VALUES
(1, 'dnse', NULL),
(2, 'binance', NULL),
(3, 'ssi', NULL),
(4, 'vix', NULL),
(5, 'dragon', NULL),
(6, 'yahoo', NULL),
(7, 'msn', NULL),
(10, 'gold', NULL),
(8, 'stock', 1),
(9, 'crypto', 2)
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('ohcl_brokers', 'id'), COALESCE(MAX(id), 1)) FROM ohcl_brokers;


-- =========================================================================
-- 2. INSERT CHO BẢNG: ohcl_products
-- =========================================================================
INSERT INTO ohcl_products (id, broker_id, name, enabled, stored) VALUES
(1, 1, 'vn30', TRUE, FALSE),
(2, 1, 'vn100', TRUE, FALSE),
(3, 1, 'future', TRUE, FALSE),
(4, 1, 'etf', TRUE, FALSE),
(5, 1, 'cw', TRUE, FALSE),
(6, 3, 'vn30', TRUE, FALSE),
(7, 3, 'vn100', TRUE, FALSE),
(8, 3, 'future', TRUE, FALSE),
(9, 3, 'etf', TRUE, FALSE),
(10, 3, 'cw', TRUE, FALSE),
(11, 4, 'vn30', TRUE, FALSE),
(12, 4, 'vn100', TRUE, FALSE),
(13, 4, 'future', TRUE, FALSE),
(14, 4, 'etf', TRUE, FALSE),
(15, 4, 'cw', TRUE, FALSE),
(16, 5, 'vn30', TRUE, FALSE),
(17, 5, 'vn100', TRUE, FALSE),
(18, 5, 'future', TRUE, FALSE),
(19, 5, 'etf', TRUE, FALSE),
(20, 5, 'cw', TRUE, FALSE),
(36, 2, 'spot', TRUE, FALSE),
(37, 2, 'future', TRUE, FALSE),
(38, 10, 'jewelry', TRUE, TRUE),
(39, 10, 'gold bullion', TRUE, TRUE)
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('ohcl_products', 'id'), COALESCE(MAX(id), 1)) FROM ohcl_products;


-- =========================================================================
-- 3. INSERT CHO BẢNG: ohcl_resolution
-- =========================================================================
INSERT INTO ohcl_resolution (id, resolution) VALUES
(1, '1D'),
(2, '1H'),
(3, '4H'),
(4, '1M'),
(5, '5m'),
(6, '1m'),
(7, '1W')
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('ohcl_resolution', 'id'), COALESCE(MAX(id), 1)) FROM ohcl_resolution;


-- =========================================================================
-- 4. INSERT CHO BẢNG: ohcl_mapping_broker_resolution
-- =========================================================================
INSERT INTO ohcl_mapping_broker_resolution (id, broker_id, resolution_id, resolution) VALUES
(1, 1, 1, '1D'),
(2, 1, 2, '1H'),
(3, 1, 3, '4H'),
(4, 1, 4, '1M'),
(5, 1, 5, '5m'),
(6, 1, 6, '1m'),
(7, 2, 1, '1d'),
(8, 2, 2, '1h'),
(9, 2, 3, '4h'),
(10, 2, 4, '1M'),
(11, 2, 5, '5m'),
(12, 2, 6, '1m'),
(13, 2, 7, '1w'),
(14, 3, 1, '1D'),
(15, 3, 2, '1H'),
(16, 3, 3, '4H'),
(17, 3, 4, '1M'),
(18, 3, 5, '5m'),
(19, 3, 6, '1m'),
(20, 3, 7, '1W'),
(21, 4, 1, '1D'),
(22, 4, 2, '1H'),
(23, 4, 3, '4H'),
(24, 4, 4, '1M'),
(25, 4, 5, '5m'),
(26, 4, 6, '1m'),
(27, 4, 7, '1W'),
(28, 5, 1, '1D'),
(29, 5, 2, '1H'),
(30, 5, 3, '4H'),
(31, 5, 4, '1M'),
(32, 5, 5, '5m'),
(33, 5, 6, '1m'),
(34, 5, 7, '1W'),
(35, 10, 1, '1D'),
(36, 10, 7, '1W'),
(37, 10, 4, '1M')
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('ohcl_mapping_broker_resolution', 'id'), COALESCE(MAX(id), 1)) FROM ohcl_mapping_broker_resolution;


-- =========================================================================
-- 5. INSERT CHO BẢNG: ohcl_broker_limitation
-- =========================================================================
INSERT INTO ohcl_broker_limitation (id, broker_id, guest_max_history_days, guest_invisible) VALUES
(1, 3, NULL, TRUE),
(2, 10, 7, FALSE)
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('ohcl_broker_limitation', 'id'), COALESCE(MAX(id), 1)) FROM ohcl_broker_limitation;


-- =========================================================================
-- 6. INSERT CHO BẢNG: ohcl_symbols
-- =========================================================================
INSERT INTO ohcl_symbols (id, broker_id, product_id, name, symbol) VALUES
(1, 10, 39, 'Vàng miếng thương hiệu SJC', 'VM-SCJ'),
(2, 10, 39, 'Vàng miếng 9999', 'VM-9999'),
(3, 10, 39, 'Nhẫn tròn 9999', 'NT-9999'),
(4, 10, 38, 'Trang sức 9999', 'TS-9999'),
(5, 10, 38, 'Trang sức 999', 'TS-999'),
(6, 10, 39, 'Nhẫn tròn 999', 'NT-999'),
(7, 10, 39, 'Nhẫn tròn 99', 'NT-99'),
(8, 10, 39, 'Nhẫn tròn 98', 'NT-98'),
(9, 10, 38, 'Trang sức 750', 'TS-750'),
(10, 10, 38, 'Trang sức 610', 'TS-610'),
(11, 10, 38, 'Trang sức 585', 'TS-585'),
(12, 10, 40, 'Bạc thỏi', 'VM-XAG'),
(13, 10, 41, 'Bạc trang sức', 'TS-XAG'),
(14, 10, 39, 'Nhẫn tròn 96', 'NT-96'),
(15, 10, 39, 'Vàng đúc', 'VD'),
(16, 10, 38, 'Trang sức 98', 'TS-98'),
(17, 10, 38, 'Trang sức 99', 'TS-99'),
(18, 10, 38, 'Tran sức 10k', 'TS-480'),
(19, 10, 39, 'Vàng thế giới', 'XAUUSD')
ON CONFLICT DO NOTHING;

SELECT setval(pg_get_serial_sequence('ohcl_symbols', 'id'), COALESCE(MAX(id), 1)) FROM ohcl_symbols;

-- ===== sys_api_map cho tenant findaily (algo 04, tenant_id 1/3 -> 4) =====
-- Mỗi row được gọi qua executor chung GET /api/admin/v1/api-map/{id} (id do
-- DB cấp, tenant resolve từ Host) hoặc route tenant-facing
-- /api/<slug>/v2/investing/api-map/{name}. Row 9 là SimpleFX WS -> SSE
-- (cần ?symbol=XAUUSD khi gọi vì stream.send dùng placeholder ["{}"]).
-- Chuyển đổi dữ liệu sang PostgreSQL sử dụng ON CONFLICT để thay thế INSERT IGNORE
INSERT INTO sys_api_map (id, tenant_id, mode, name, url, parser) VALUES
(1, 4, 4, 'get-all-symbols-in-vn30', 'https://bgapidatafeed.vps.com.vn/getlistckindex/VN30', '["Iter"]'),
(2, 4, 4, 'get-all-symbols-in-vn100', 'https://bgapidatafeed.vps.com.vn/getlistckindex/VN100', '["Iter"]'),
(3, 4, 4, 'get-all-symbols-in-penny', 'https://bgapidatafeed.vps.com.vn/getlistckindex/VNSML', '["Iter"]'),
(4, 4, 4, 'get-all-symbols-in-midcap', 'https://bgapidatafeed.vps.com.vn/getlistckindex/VNMID', '["Iter"]'),
(5, 4, 4, 'get-all-symbols-in-etf', 'https://bgapidatafeed.vps.com.vn/getlistckindex/hsx_e', '["Iter"]'),
(6, 4, 4, 'get-exchange-rate-from-vcb', 'https://www.vietcombank.com.vn/api/exchangerates?date={}', '[{"Match": "Data"}, "Iter", {"Select": ["currencyCode", "sell", "cash"]}]'),
(7, 4, 4, 'get-all-symbols-in-hsx', 'https://api.hsx.vn/l/api/v1/1/securities/stock?pageIndex={}&pageSize={}&alphabet=&sectorId=', '[{"Match": "Code"}, "Iter"]'),
(8, 4, 4, 'get-region-of-specific-ip', 'http://ip-api.com/json/:0', '[{"Match": "regionName"}]'),
(9, 4, 4, 'simplefx-xauusd-quotes', 'wss://web-quotes-core.simplefx.com/websocket/quotes', '[{"Match": "d"}, "Iter"]')

ON CONFLICT DO NOTHING;

-- WebSocket→SSE config for SimpleFX XAUUSD quotes (see dynapi stream bridge).
UPDATE sys_api_map
SET stream = '{"send":[
  {"p":"/lastprices/list","i":1,"d":["{}"]},
  {"p":"/subscribe/addList","i":2,"d":["{}"]}
]}'::jsonb
WHERE tenant_id = 4 AND name = 'simplefx-xauusd-quotes' AND mode = 4;

-- ĐỒNG BỘ LẠI SEQUENCE (Cực kỳ quan trọng)
-- Vì chúng ta dùng BIGINT GENERATED BY DEFAULT AS IDENTITY và chèn ID thủ công (1 đến 8),
-- câu lệnh dưới đây sẽ giúp Postgres cập nhật lại con trỏ sequence nội bộ để các bản ghi tự động tăng sau này không bị lỗi trùng khóa (Duplicate Key).
SELECT setval(pg_get_serial_sequence('sys_api_map', 'id'), COALESCE(MAX(id), 1)) FROM sys_api_map;

-- Render screen cho /gia-vang-the-gioi qua GraphQL render surface
-- (screenByPath/screen). Route tạm gỡ (page đã xoá) nhưng giữ screen +
-- section để bật lại; GoldCandleChart đã đăng ký ở cả hai registry
-- (bundle/src/ui/registry.rs + frontend sites/render/registry.ts).
INSERT INTO sys_ui_screen (tenant_id, screen_key, route, doc, data_version, active)
VALUES (
  4,
  'gold-chart',
  '/gia-vang-the-gioi',
  -- doc là raw Screen object (exporter đọc thẳng từng row thành bundle::Screen,
  -- không bọc trong { version, screens }).
  '{
    "id": "gold-chart",
    "route": "/gia-vang-the-gioi",
    "title": "Biểu đồ vàng thế giới XAUUSD",
    "data": [],
    "tokens": {},
    "sections": [
      {
        "id": "chart",
        "component": "GoldCandleChart",
        "hydration": "load",
        "props": {
          "content": {"broker": "simplefx", "symbol": "XAUUSD", "resolution": "1H", "initial_candles": []},
          "style": {"variant": "default", "tokens": {}},
          "layout": {}
        },
        "bindings": {}
      }
    ]
  }'::jsonb,
  'findaily-seed-v1',
  1
)
ON CONFLICT DO NOTHING;

INSERT INTO sys_ui_meta (tenant_id, ui_version)
VALUES (4, 1)
ON CONFLICT (tenant_id) DO UPDATE SET ui_version = EXCLUDED.ui_version;
\endif
