-- Catalog bootstrap for the dev petverse tenant (id=2, slug=petverse).
-- Populated from pkgs/backend/crates/features/data/tests/fixtures/sheets/good
-- so /api/petverse/v1/* has data on a fresh database.
--
-- Idempotent: if the tenant already has an active version, this file does nothing.
-- Otherwise it creates one active version and replaces its documents/meta.

-- Dev fixtures only: 50 writes this placeholder when it seeds petverse.local.
SELECT EXISTS (
  SELECT 1 FROM sys_key_version
  WHERE id = 1 AND key_hash = 'dev-master-key-hash-placeholder'
)::text AS seed_dev \gset
\if :seed_dev

BEGIN;

DO $$
DECLARE
    v_id bigint;
BEGIN
    IF EXISTS (
        SELECT 1 FROM sys_catalog_version
        WHERE tenant_id = 2 AND active = 1
    ) THEN
        RAISE NOTICE 'tenant 2 already has an active catalog version; skipping catalog seed';
        RETURN;
    END IF;

    INSERT INTO sys_catalog_version
        (tenant_id, data_version, generated_at, doc_count, avg_doc_len, index_format, active)
    VALUES (2, 'dev-2026-12-17', NOW(), 2, 0, 1, 1)
    RETURNING id INTO v_id;

    INSERT INTO sys_catalog_doc
        (version_id, doc_idx, product_id, price_value, payload, search_text)
    VALUES
        (v_id, 0, 'prod_001', NULL,
         '{"id":"prod_001","name":"Royal Canin Hair & Skin","image_url":"/images/prod_001.svg","price":"~ 230.000đ/1kg","brand":"royal-canin","product_type":"dry","life_stage":"adult","species":"cat","health_needs":["skin","hairball"],"nutrition":{"protein":30.0,"fat":15.0,"fiber":5.0,"moisture":10.0,"calcium":1.2,"phosphorus":1.0,"carb":20.0},"description":"Hỗ trợ da và lông","ingredients":"Cơm gà; dầu cá","highlights":["Bóng lông","da khỏe"],"warnings":["Không dùng cho mèo con"]}',
         ''),
        (v_id, 1, 'prod_002', NULL,
         '{"id":"prod_002","name":"Pate Instinctive","image_url":"/images/prod_002.svg","price":"~ 41.000đ/1 lon","brand":"royal-canin","product_type":"wet","life_stage":"adult","species":"cat","health_needs":[],"nutrition":{"protein":9.0,"fat":6.0,"fiber":1.0,"moisture":81.0,"calcium":0.3,"phosphorus":0.4,"carb":3.0},"description":"Pate mềm","ingredients":"","highlights":[],"warnings":[]}',
         '');

    INSERT INTO sys_catalog_meta (version_id, kind, payload) VALUES
        (v_id, 'filters',
         '[
           {"category":"product_type","title":"Loại thức ăn","options":[
             {"label":"Hạt khô","value":"dry"},
             {"label":"Ướt","value":"wet"}
           ]},
           {"category":"health_need","title":"Sức khỏe","options":[
             {"label":"Thận","value":"kidney"}
           ]}
         ]'),
        (v_id, 'navigation',
         '[{"label":"Trang chủ","url":"/","sort":"0"},{"label":"Mèo","url":"/category/meo","sort":"1"}]'),
        (v_id, 'site',
         '{"copyright":"© 2026 LazyCatPetverse","announcement":"Tham khảo dinh dưỡng"}');
END $$;

COMMIT;
\endif
