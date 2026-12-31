-- Petverse home/search UI screens (tenant id=2, dev marker như 55).
-- Chip home là dữ liệu: mỗi item khai `query` tường minh (đích /search),
-- frontend không còn suy diễn category từ value hay fallback hardcode.
-- Export sang bundle qua bundle_generate (sys_ui_screen active=1).

DO $seed$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM sys_key_version
        WHERE id = 1 AND key_hash = 'dev-master-key-hash-placeholder'
    ) THEN
        RAISE NOTICE '56-seed-petverse-ui-screens: dev marker missing; skipping';
        RETURN;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM sys_tenant WHERE id = 2 AND host = 'petverse.local'
    ) THEN
        RAISE NOTICE '56-seed-petverse-ui-screens: petverse.local tenant missing; skipping';
        RETURN;
    END IF;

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
