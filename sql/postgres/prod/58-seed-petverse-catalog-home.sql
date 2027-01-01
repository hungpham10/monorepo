-- Petverse production seed (tenant 2, lazycatpetverse.dpdns.org): catalog +
-- home/search UI screens, generated from 55/56 dev seeds with prod guards.
-- Run: psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f sql/postgres/prod/58-seed-petverse-catalog-home.sql
-- Idempotent: catalog skips when figma-2026-12-29 exists; screens ON CONFLICT DO NOTHING.

-- Catalog bootstrap from the Figma design (Lazy Cat Petverse, mobile frames
-- 3826:1076 Search, 3943:11581 Detail) for the dev petverse tenant (id=2).
--
-- Replaces the 2-product dev seed in 51-seed-catalog.sql with the 6 distinct
-- products visible in the design, the full filter vocabulary, the 5-item
-- footer navigation, and the full footer copy. Images are stored in S3
-- (petverse/catalog/) and served through the /img/products/ filemap.
--
-- Production variant of 55 (tenant 2 = lazycatpetverse.dpdns.org). Idempotent:
-- skips when the figma-2026-12-29 version already exists.
DO $seed$
DECLARE
    v_id bigint;
BEGIN


    IF EXISTS (
        SELECT 1 FROM sys_catalog_version
        WHERE tenant_id = 2 AND data_version = 'figma-2026-12-29'
    ) THEN
        RAISE NOTICE '55-seed-petverse-figma-catalog: figma-2026-12-29 already published; skipping';
        RETURN;
    END IF;

    UPDATE sys_catalog_version SET active = NULL WHERE tenant_id = 2 AND active = 1;

    INSERT INTO sys_catalog_version
        (tenant_id, data_version, generated_at, doc_count, avg_doc_len, index_format, active)
    VALUES (2, 'figma-2026-12-29', NOW(), 6, 0, 1, 1)
    RETURNING id INTO v_id;

    INSERT INTO sys_catalog_doc
        (version_id, doc_idx, product_id, price_value, payload, search_text)
    VALUES
        (v_id, 0, 'prod_001', 230000,
         $json${"id":"prod_001","name":"Royal Canin Hair & Skin","image_url":"/img/products/rc-hair-skin.png","price":"~ 230.000đ/1kg","brand":"Royal Canin","product_type":"dry","life_stage":"adult","species":"cat","health_needs":["skin","hairball"],"nutrition":{"protein":30.0,"fat":15.0,"fiber":5.0,"moisture":10.0,"calcium":1.2,"phosphorus":1.0,"carb":20.0},"description":"Hỗ trợ da và lông","ingredients":"Cơm gà; dầu cá","highlights":["Bóng lông","da khỏe"],"warnings":["Không dùng cho mèo con"]}$json$,
         ''),
        (v_id, 1, 'prod_002', 41000,
         $json${"id":"prod_002","name":"Pate cho mèo Royal Canin Adult Instinctive Loaf in Sauce","image_url":"/img/products/rc-adult-instinctive.png","price":"~ 41.000đ/1 lon","brand":"Royal Canin","product_type":"wet","life_stage":"adult","species":"cat","health_needs":[],"nutrition":{"protein":9.0,"fat":6.0,"fiber":1.0,"moisture":81.0,"calcium":0.3,"phosphorus":0.4,"carb":3.0},"description":"Pate mềm","ingredients":"","highlights":[],"warnings":[]}$json$,
         ''),
        (v_id, 2, 'prod_003', 32000,
         $json${"id":"prod_003","name":"Thức ăn ướt cho mèo Royal Canin Aging 12+ Thin Slices","image_url":"/img/products/rc-aging-12.png","price":"~ 32.000đ/1 lon","brand":"Royal Canin","product_type":"wet","life_stage":"senior","species":"cat","health_needs":[],"nutrition":{"protein":9.5,"fat":4.5,"fiber":1.5,"moisture":80.0,"calcium":0.25,"phosphorus":0.2,"carb":3.0},"description":"Thức ăn ướt cho mèo từ 12 tuổi trở lên.","ingredients":"","highlights":[],"warnings":[]}$json$,
         ''),
        (v_id, 3, 'prod_004', 80000,
         $json${"id":"prod_004","name":"Catsrang All Stages","image_url":"/img/products/catsrang-all-stages.png","price":"~ 80.000đ/1kg","brand":"Catsrang","product_type":"dry","life_stage":"adult","species":"cat","health_needs":["hairball","urinary"],"nutrition":{"protein":30.0,"fat":12.0,"fiber":4.0,"moisture":10.0,"calcium":1.0,"phosphorus":0.9,"carb":32.0},"description":"Thức ăn hạt cho mèo mọi lứa tuổi.","ingredients":"Bột thịt gà, Bột ngô, Bột cá ngừ, Dầu gà, Protein thực vật, Bột củ cải đường, Hạt lanh, Men bia, Muối, L-lysine, DL-methionine, L-threonine, Taurine, Keo ong, Fructooligosacarit, Chiết xuất Yucca, Chất chống oxy hóa tự nhiên (Tocopherol a, B, 7, 8, dầu hương thảo), Vitamin bổ sung (Vitamin A, Vitamin D, Vitamin E, Vitamin K, Thiamin (B1), Riboflavin ( B2), Pyridoxine (B6), Pantothenic acid (B5), Biotin (B8), Folic acid (B9), Niacin (B3), Cyanocobalamin (B12), Ascorbic acid (C)), Choline chloride, Khoáng chất bổ sung (Sắt (Fe), Đồng (Cu), Kẽm (Zn), Selen (Se), Mangan (Mn), lodine (I), Coban (Co)), Kali clorua","highlights":["Tiêu búi lông","Ngừa sỏi nhẹ"],"warnings":["Tro rất cao (12%), nguy cơ đọng sỏi nếu lười uống nước"]}$json$,
         ''),
        (v_id, 4, 'prod_005', NULL,
         $json${"id":"prod_005","name":"Thức ăn hạt cho mèo trưởng thành","image_url":"/img/products/catsrang-adult.png","price":"","brand":"Catsrang","product_type":"dry","life_stage":"adult","species":"cat","health_needs":[],"nutrition":{"protein":30.0,"fat":12.0,"fiber":5.0,"moisture":10.0,"calcium":1.1,"phosphorus":0.9,"carb":33.0},"description":"Thức ăn hạt cho mèo trưởng thành.","ingredients":"","highlights":[],"warnings":[]}$json$,
         ''),
        (v_id, 5, 'prod_006', NULL,
         $json${"id":"prod_006","name":"Thức ăn hạt cho mèo nhỏ","image_url":"/img/products/catsrang-kitten.png","price":"","brand":"Catsrang","product_type":"dry","life_stage":"kitten","species":"cat","health_needs":[],"nutrition":{"protein":33.0,"fat":15.0,"fiber":4.0,"moisture":10.0,"calcium":1.2,"phosphorus":1.0,"carb":29.0},"description":"Thức ăn hạt cho mèo con.","ingredients":"","highlights":[],"warnings":[]}$json$,
         '');

    INSERT INTO sys_catalog_meta (version_id, kind, payload) VALUES
        (v_id, 'filters',
         $json$[
           {
                      "category": "product_type",
                      "title": "Loại thức ăn",
                      "options": [
                                 {
                                            "label": "Hạt khô",
                                            "value": "dry",
                                            "bg": "#E8F0FE",
                                            "fg": "#2456A6"
                                 },
                                 {
                                            "label": "Thức ăn ướt",
                                            "value": "wet",
                                            "bg": "#FCE8D5",
                                            "fg": "#9A4D16"
                                 },
                                 {
                                            "label": "Bánh thưởng",
                                            "value": "treat",
                                            "bg": "#F9E2E7",
                                            "fg": "#A83252"
                                 }
                      ],
                      "param": "type",
                      "control": "multi"
           },
           {
                      "category": "life_stage",
                      "title": "Độ tuổi",
                      "options": [
                                 {
                                            "label": "Mèo con",
                                            "value": "kitten",
                                            "bg": "#E4F2E8",
                                            "fg": "#315D43"
                                 },
                                 {
                                            "label": "Mèo trưởng thành",
                                            "value": "adult",
                                            "bg": "#EDF3EE",
                                            "fg": "#315D43"
                                 },
                                 {
                                            "label": "Mèo lớn tuổi",
                                            "value": "senior",
                                            "bg": "#E8EDE7",
                                            "fg": "#526357"
                                 },
                                 {
                                            "label": "Mọi lứa tuổi",
                                            "value": "all",
                                            "bg": "#F0F3F0",
                                            "fg": "#526357"
                                 }
                      ],
                      "param": "life_stage",
                      "control": "multi"
           },
           {
                      "category": "species",
                      "title": "Loại thú cưng",
                      "options": [
                                 {
                                            "label": "Mèo",
                                            "value": "cat"
                                 },
                                 {
                                            "label": "Chó",
                                            "value": "dog"
                                 }
                      ],
                      "param": "species",
                      "control": "multi"
           },
           {
                      "category": "health_need",
                      "title": "Nhu cầu sức khỏe",
                      "options": [
                                 {
                                            "label": "Da & lông",
                                            "value": "skin",
                                            "bg": "#FCE8D5",
                                            "fg": "#9A4D16"
                                 },
                                 {
                                            "label": "Tiêu hóa",
                                            "value": "digestive",
                                            "bg": "#EAF3EF",
                                            "fg": "#416B59"
                                 },
                                 {
                                            "label": "Tiết niệu",
                                            "value": "urinary",
                                            "bg": "#E8F0FE",
                                            "fg": "#2456A6"
                                 },
                                 {
                                            "label": "Thận",
                                            "value": "kidney",
                                            "bg": "#F0ECF8",
                                            "fg": "#68518D"
                                 },
                                 {
                                            "label": "Búi lông",
                                            "value": "hairball",
                                            "bg": "#F7EBEF",
                                            "fg": "#92536A"
                                 },
                                 {
                                            "label": "Răng miệng",
                                            "value": "dental"
                                 },
                                 {
                                            "label": "Khớp",
                                            "value": "joint"
                                 },
                                 {
                                            "label": "Cân nặng",
                                            "value": "weight",
                                            "bg": "#FBF0DF",
                                            "fg": "#89652E"
                                 },
                                 {
                                            "label": "Tim mạch",
                                            "value": "heart"
                                 },
                                 {
                                            "label": "Đề kháng",
                                            "value": "immunity"
                                 },
                                 {
                                            "label": "Kích thích ăn uống",
                                            "value": "appetite"
                                 },
                                 {
                                            "label": "Bụng nhạy cảm",
                                            "value": "sensitive"
                                 },
                                 {
                                            "label": "Mèo triệt sản",
                                            "value": "neutered",
                                            "bg": "#F9E2E7",
                                            "fg": "#A83252"
                                 }
                      ],
                      "param": "health_need",
                      "control": "multi"
           },
           {
                      "category": "price",
                      "title": "Mức giá",
                      "options": [
                                 {
                                            "label": "Dưới 50.000đ",
                                            "value": "lt-50k",
                                            "min": 0,
                                            "max": 50000
                                 },
                                 {
                                            "label": "50.000đ - 150.000đ",
                                            "value": "50k-150k",
                                            "min": 50000,
                                            "max": 150000
                                 },
                                 {
                                            "label": "150.000đ - 350.000đ",
                                            "value": "150k-350k",
                                            "min": 150000,
                                            "max": 350000
                                 },
                                 {
                                            "label": "350.000đ - 700.000đ",
                                            "value": "350k-700k",
                                            "min": 350000,
                                            "max": 700000
                                 }
                      ],
                      "param": "price",
                      "control": "single"
           },
           {
                      "category": "brand",
                      "title": "Thương hiệu",
                      "options": [
                                 {
                                            "label": "Cesar",
                                            "value": "Cesar"
                                 },
                                 {
                                            "label": "Diamond",
                                            "value": "Diamond"
                                 },
                                 {
                                            "label": "Ganador",
                                            "value": "Ganador"
                                 },
                                 {
                                            "label": "Happy Dog",
                                            "value": "Happy Dog"
                                 },
                                 {
                                            "label": "Hill's",
                                            "value": "Hill's"
                                 },
                                 {
                                            "label": "Me-O",
                                            "value": "Me-O"
                                 },
                                 {
                                            "label": "Nutrience",
                                            "value": "Nutrience"
                                 },
                                 {
                                            "label": "Pedigree",
                                            "value": "Pedigree"
                                 },
                                 {
                                            "label": "Purina Pro Plan",
                                            "value": "Purina Pro Plan"
                                 },
                                 {
                                            "label": "Royal Canin",
                                            "value": "Royal Canin"
                                 },
                                 {
                                            "label": "SmartHeart",
                                            "value": "SmartHeart"
                                 },
                                 {
                                            "label": "Whiskas",
                                            "value": "Whiskas"
                                 }
                      ],
                      "param": "brand",
                      "control": "tiles"
           }
]$json$),
        (v_id, 'navigation',
         $json$[
           {"label":"Trang chủ","url":"/","sort":"0"},
           {"label":"Mèo","url":"/category/meo","sort":"1"},
           {"label":"Chó","url":"/category/cho","sort":"2"},
           {"label":"Kiến thức","url":"/kiến-thức","sort":"3"},
           {"label":"Lazy Cat","url":"/lazy-cat","sort":"4"}
         ]$json$),
        (v_id, 'site',
         $json${
           "copyright":"© 2026 LazyCatPetverse. All rights reserved.",
           "announcement":"*Mọi thông tin trên website mang tính chất tham khảo dinh dưỡng và không thay thế cho chẩn đoán hay chỉ định từ bác sĩ thú y."
         }$json$);
END $seed$;

-- Petverse home/search UI screens (tenant id=2, production variant of 56).
-- Chip home là dữ liệu: mỗi item khai `query` tường minh (đích /search),
-- frontend không còn suy diễn category từ value hay fallback hardcode.
-- Export sang bundle qua bundle_generate (sys_ui_screen active=1).

DO $seed$
BEGIN


    INSERT INTO sys_ui_screen (tenant_id, screen_key, route, doc, data_version, active)
    VALUES
    (
        2, 'home', '/',
        $doc${
          "id": "home",
          "route": "/",
          "title": "Trang chủ",
          "data": [],
          "tokens": {},
          "sections": [
            {
              "id": "search",
              "component": "SearchHero",
              "hydration": "load",
              "props": {
                "content": {"placeholder": "Nhập tên hạt, pate...", "submit_to": "/search", "suggestions": []},
                "style": {"variant": "default", "tokens": {}},
                "layout": {}
              },
              "bindings": {}
            },
            {
              "id": "chips",
              "component": "FilterChips",
              "hydration": "load",
              "props": {
                "content": {
                  "items": [
                    {"label": "Trị kén ăn", "value": "appetite", "image_url": "/img/products/chip-appetite.svg", "bg": "#FCF0DD", "query": "health_need=appetite"},
                    {"label": "Bụng nhạy cảm", "value": "sensitive", "image_url": "/img/products/chip-sensitive.svg", "bg": "#DDFCEB", "query": "health_need=sensitive"},
                    {"label": "Pate, Súp thưởng", "value": "wet_treat", "image_url": "/img/products/chip-wet.svg", "bg": "#F2DDFC", "query": "type=wet,treat"},
                    {"label": "Ngừa sỏi thận", "value": "kidney", "image_url": "/img/products/chip-kidney.svg", "bg": "#E7E9FF", "query": "health_need=kidney"},
                    {"label": "Mèo thừa cân", "value": "weight", "image_url": "/img/products/chip-weight.svg", "bg": "#FFE7E7", "query": "health_need=weight"},
                    {"label": "Hạt khô giòn rụm", "value": "dry", "image_url": "/img/products/chip-dry.svg", "bg": "#FFEFE7", "query": "type=dry"}
                  ],
                  "selected": []
                },
                "style": {"variant": "default", "tokens": {}},
                "layout": {}
              },
              "bindings": {}
            },
            {
              "id": "feedback",
              "component": "FeedbackForm",
              "hydration": "visible",
              "props": {
                "content": {"heading": "Chưa tìm thấy loại hạt/pâté bạn cần?", "subtitle": "Gửi tên sản phẩm hoặc góp ý, LazyCatPetverse sẽ cập nhật ngay cho bạn!", "placeholder": "Nhập góp ý, tên sản phẩm bạn cần...", "cta": "Gửi Ngay"},
                "style": {"variant": "default", "tokens": {}},
                "layout": {}
              },
              "bindings": {}
            }
          ]
        }$doc$,
        'petverse-ui-v1', 1
    ),
    (
        2, 'search', '/search',
        $doc${
          "id": "search",
          "route": "/search",
          "title": "Tìm kiếm",
          "data": ["products"],
          "tokens": {},
          "sections": [
            {
              "id": "search",
              "component": "SearchHero",
              "hydration": "load",
              "props": {
                "content": {"placeholder": "Nhập tên hạt, pate...", "suggestions": [], "show_filter": true},
                "style": {"variant": "default", "tokens": {}},
                "layout": {}
              },
              "bindings": {}
            },
            {
              "id": "grid",
              "component": "ProductGrid",
              "hydration": "visible",
              "props": {
                "content": {"items": []},
                "style": {"variant": "default", "tokens": {}},
                "layout": {}
              },
              "bindings": {"items": {"source": "products"}}
            },
            {
              "id": "compare",
              "component": "CompareBar",
              "hydration": "idle",
              "props": {
                "content": {},
                "style": {"variant": "default", "tokens": {}},
                "layout": {}
              },
              "bindings": {}
            }
          ]
        }$doc$,
        'petverse-ui-v1', 1
    )
    ON CONFLICT DO NOTHING;

    INSERT INTO sys_ui_meta (tenant_id, ui_version)
    VALUES (2, 1)
    ON CONFLICT (tenant_id) DO UPDATE SET ui_version = EXCLUDED.ui_version;
END $seed$;
