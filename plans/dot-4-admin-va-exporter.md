# Đợt 4 — Admin & exporter

**Mục tiêu:** Postgres trở thành nguồn sự thật vận hành: admin API trên socket
riêng (OIDC JWT + RBAC phân cấp), vault mã hoá secret, exporter sinh bundle
atomic, warm start không cần DB.

**Phụ thuộc:**
- Track A: 1A–1B (restapi model) + 1E D1.2 (tenant_id NOT NULL). **Không cần** 1C.1+/1D/1E.2.
- Track B: Track A + 1C.1+ (Assembly) + 1E.2 (`bundle`) + Đợt 2 (serve_all/D2) + Đợt 3 (Snapshot/TenantRuntime).
**Ước lượng:** 2–3 tuần (Track A ~1 tuần, Track B ~2 tuần).
**Docs:** `docs/02 §6`, `docs/05`, `docs/06 §7–10`.

## Track A — Foundation `tenant/auth/token` (Ưu tiên, chạy song song 1C.1+)

```text
S1 → S2 → S3 → S4 → S5
```

### S1 — SQL baseline (D1.2 + RBAC/host_slug/key_version + platform seed + token_id nullable)

**File**
```text
sql/postgres/03-create-tables-of-sys.sql
sql/postgres/05-create-rbac-and-key-version.sql        # mới
sql/postgres/dev/50-init-tenant.sql                    # cập nhật
sql/mysql/03-create-tables-of-sys.sql
sql/mysql/05-create-rbac-and-key-version.sql           # mới
sql/mysql/dev/*                                        # seed tương ứng
```

**Bước**
1. `sys_token_map.tenant_id` → `NOT NULL` (D1.2).
2. Tạo bảng mới theo `docs/05`:
   - `sys_host_slug` (host, slug, created_at, PK (host,slug), FK host → sys_tenant.host, check slug).
   - `sys_role` (id, tenant_id, name, parent_id self FK nullable, permissions JSONB/JSON, unique tenant+name, check no self parent).
   - `sys_role_map` (id, tenant_id, oidc_claim, claim_value, role_id FK, unique tenant+claim+value).
   - `sys_key_version` (id, key_hash unique, state, created_at, retired_at).
3. Bổ sung `sys_tenant`: `brand`, `theme` JSONB/JSON, `active` (default TRUE), giữ cột OIDC legacy.
4. `sys_user.token_id` → **nullable** (migration). Không lưu plaintext token `abt_*`.
5. Seed platform tenant: `id=1`, host `platform.internal`, slug `platform`, active; admin role + `sys_role_map` claim `roles`/`admin`.

**Verify**
- Docker Postgres trống áp `00,03,04,05,dev/50` thành công.
- `psql` kiểm tra `sys_token_map.tenant_id` NOT NULL; có `sys_host_slug/sys_role/sys_role_map/sys_key_version`; `sys_user.token_id` nullable.

---

### S2 — `petverse-crypto` (library)

**Files**
```text
pkgs/backend/crates/libraries/crypto/Cargo.toml
pkgs/backend/crates/libraries/crypto/src/{lib.rs,master_key.rs,vault.rs,error.rs}
pkgs/backend/Cargo.toml
```

**Bước**
1. `MasterKey::from_env()` / `parse()` hỗ trợ 32-byte raw/hex/base64.
2. `seal(master, aad, plaintext) -> Vec<u8>` / `open(master, aad, blob) -> Vec<u8>` (AES-256-GCM versioned `0x01||nonce(12)||ct+tag`).
3. Helpers: sha256 hash, constant-time compare.

**Verify**
- `cd pkgs/backend && cargo test -p petverse-crypto`
- `cd pkgs/backend && cargo clippy -p petverse-crypto --all-targets -- -D warnings`

---

### S3 — `petverse-tenant` (feature)

**Files**
```text
pkgs/backend/crates/features/tenant/Cargo.toml
pkgs/backend/crates/features/tenant/src/{lib.rs,store.rs,rbac.rs,validation.rs,error.rs}
pkgs/backend/crates/features/tenant/src/entity/{mod.rs,tenant.rs,host_slug.rs,oidc.rs,token_map.rs,user.rs,role.rs,role_map.rs,sitemap.rs,filemap.rs,key_version.rs}
pkgs/backend/crates/features/tenant/tests/store_pg.rs        # #[ignore]
pkgs/backend/Cargo.toml
```

**Bước**
1. `connect(database_url)` + `ping()`; pool từ env.
2. Entity mapping theo SQL S1.
3. `TenantStore` methods tối thiểu:
   - tenant/host: `tenant_by_host`, `tenant_id_by_host`, `list_tenants`, `upsert_tenant`.
   - oidc: `oidc_config(tenant_id, name)` (trả secret ref IDs, **không** decrypt).
   - roles/maps: `list_roles`, `upsert_role`, `list_role_maps`, `upsert_role_map`.
   - secrets metadata: `put_token_blob`, `get_token_blob`, `delete_token_blob`, `list_token_services` (không plaintext).
   - sitemap/filemap (tối thiểu cho auth+token).
4. RBAC validation trước ghi: reject self-parent/cross-tenant/cycle/depth>8 → lỗi domain (`InvalidRbac`).
5. `role_closure(tenant_id)` trả map role → permissions/ancestors đã đóng.
6. Validation helpers: `normalize_host`, `validate_slug`, `validate_path_prefix` (dùng chung exporter sau).

**Verify**
- `cd pkgs/backend && cargo test -p petverse-tenant`
- `cd pkgs/backend && cargo clippy -p petverse-tenant --all-targets -- -D warnings`
- `DATABASE_URL=... cargo test -p petverse-tenant -- --ignored`

---

### S4 — `petverse-token` (feature)

**Files**
```text
pkgs/backend/crates/features/token/Cargo.toml
pkgs/backend/crates/features/token/src/{lib.rs,service_token.rs,user_token.rs,hash.rs,error.rs}
pkgs/backend/crates/features/token/tests/token_pg.rs         # #[ignore]
pkgs/backend/Cargo.toml
```

**Bước**
1. Service token (`sys_token_map`):
   - `put(tenant_id, service, plaintext)` => `seal` với AAD `<tenant_id>:<service>` rồi upsert.
   - `get(tenant_id, service)` => đọc blob rồi `open`.
   - `delete/list` (list không plaintext).
   - Cache decrypt RAM TTL 60s; invalidate khi put/delete.
2. User token `abt_*` (`sys_user`):
   - `issue(tenant_id, user_id, expires_at)` tạo `abt_<base64url 32 bytes>`, lưu `sha256` hex; plaintext trả đúng 1 lần.
   - `resolve(...)` kiểm tra hash + revoked + expired + tenant, cập nhật `last_used_at`.
   - `revoke(...)`.
3. Không lưu plaintext `abt_*` (chỉ hash). `token_id` nullable (S1 migration).

**Verify**
- `cd pkgs/backend && cargo test -p petverse-token`
- `cd pkgs/backend && cargo clippy -p petverse-token --all-targets -- -D warnings`
- `DATABASE_URL=... cargo test -p petverse-token -- --ignored`

---

### S5 — `petverse-auth` (feature)

**Files**
```text
pkgs/backend/crates/features/auth/Cargo.toml
pkgs/backend/crates/features/auth/src/{lib.rs,config.rs,jwks.rs,verify.rs,rbac.rs,extractor.rs,error.rs}
pkgs/backend/Cargo.toml
```

**Bước**
1. `AdminAuthConfig` load từ platform tenant OIDC (`platform.internal`, name từ `ADMIN_OIDC_NAME`, mặc định `admin`); env fallback chỉ dev.
2. JWKS cache RAM TTL 300s; refresh khi gặp `kid` lạ (throttle 60s); lỗi fetch => `AuthUnavailable`.
3. Verify JWT: `RS256` (hoặc alg cấu hình), từ chối `none/HS*` khi không phù hợp; kiểm `iss/aud/exp/nbf/signature`.
4. Map claim role -> `sys_role_map` -> role closure/permissions (`tenant:read`, `token:write`, `rbac:manage`, `ops:rebuild`, `bundle:export`).
5. Actix extractor `AdminUser`:
   - đọc Bearer token.
   - 401 khi thiếu/sai token + `WWW-Authenticate: Bearer`.
   - 403 khi thiếu permission.
   - 503 khi auth config/JWKS unavailable.
6. Test fixture JWT cục bộ (không gọi IdP thật).

**Verify**
- `cd pkgs/backend && cargo test -p petverse-auth`
- `cd pkgs/backend && cargo clippy -p petverse-auth --all-targets -- -D warnings`

---

### S6 — Wiring tối thiểu

**Files (tuỳ chọn)**
```text
pkgs/backend/crates/features/admin/Cargo.toml
pkgs/backend/crates/features/admin/src/lib.rs
pkgs/backend/Cargo.toml
```

**Bước**
1. `AdminServices` façade (TenantStore + TokenService + AuthService + MasterKey).
2. Hàm nội bộ: `authenticate_admin`, `get_tenant_auth_config`, `put/get/list/delete service token`, `issue/resolve/revoke user token`, `list_roles`...
3. **Chưa mount** admin HTTP listener cho đến khi A2.3 `serve_all` sẵn (Đợt 2).

**Verify**
- `cd pkgs/backend && cargo test -p petverse-crypto -p petverse-tenant -p petverse-token -p petverse-auth`
- `cd pkgs/backend && cargo clippy -p petverse-crypto -p petverse-tenant -p petverse-token -p petverse-auth --all-targets -- -D warnings`

---

## Track B — Exporter + Admin routes + Warm start (sau Track A + 1C.1+ + 1E.2 + Đợt 2)

> Chỉ bắt đầu khi: Track A xong, 1C.1+ có `Assembly`, 1E.2 có `bundle`/`catalog`, Đợt 2 có `serve_all` + D2 schema.

### X1.3 — Bundle exporter
*(Giữ nguyên logic, nhưng dùng `bundle` + `TenantStore` từ Track A)*

**Trigger policy (chốt 2026-12-10):**

1. **Sau mỗi admin mutation đụng config tenant** (tenant/host/role/role-map/theme/OIDC/sitemap/filemap) → schedule export, **debounce 2s** (gộp các mutation liên tiếp thành 1 lần ghi).
2. **Thủ công:** endpoint admin `POST /api/admin/v1/bundle/export` (permission `bundle:export`) → export ngay, trả `version` mới. Đồng bộ hoặc 202 + job? — đồng bộ, export rẻ (1 txn read).
3. **Boot:** `BUNDLE_FILE` thiếu → exporter rebuild từ DB trước khi public listener mở (xem X1.4); file hỏng → giữ file cũ nếu còn, không đè.
4. **Định kỳ (fallback):** mỗi 10 phút export một lần để tự chữa khi ai đó sửa DB ngoài luồng admin. Export không đổi nội dung → không bump `version`, không ghi file.
5. **Version:** đơn điệu tăng, lưu trong file bundle (`version`); consumer reject version lạ (xem `docs/06 §11`).
6. **Retention:** giữ tối thiểu N bản trước (`OPS_ROLLBACK`, mặc định 3) để rollback tay.
7. **`/var/lib/lazycat` là volume** ở tầng deploy — image COPY bundle fixture chỉ là fallback lúc dev; runtime exporter ghi đè. Không gắn volume = deploy image mới mất bundle runtime (đã ghi chú ở `docs/06 §7`).

### X1.6 — Encrypted OIDC secrets trong bundle
- Format bundle secret: JSON `{v, nonce_b64, ct_b64}` (base64). AAD bundle = `<tenant_id>:oidc:<name>:client_secret|session_secret`.
- **Không copy** ciphertext DB (vault blob `0x01||nonce||ct+tag`, AAD `<tenant_id>:<service>`).
- Exporter: decrypt DB vault -> encrypt bundle format.

### D4 — `auth` (admin OIDC)
- Đã có trong S5. Track B dùng extractor cho admin HTTP routes.

### D6 — Admin listener + routes
- Phụ thuộc A2.3 `serve_all` (Đợt 2) + `Binding::Uds("/var/run/lazycat-admin.sock")`.
- Routes `/api/admin/v1/*` với permission như plan cũ.

### X1.4 — Warm start + fail modes
- Phụ thuộc Đợt 3 `TenantRuntime` + Đợt 2 `serve_all`.

### RG4 — UI screen publish/rollback (Đợt 3b)
- Bảng `sys_ui_screen` + `sys_ui_meta` theo `docs/05 §3.15`; CRUD draft + `publish` (validate `validate_ui` → 422 khi sai) + `rollback` trên admin socket. Chi tiết + file/verify: `plans/dot-3b-render-graphql.md` RG4.
- Exporter (X1.3) merge các screen đã publish vào `Tenant.ui` (`docs/06 §2.4`); không có screen nào published → không xuất field `ui`. Trigger export thêm: publish/rollback UI → schedule export như các mutation config khác.

---

## Checkpoint Track A (C4-A)

| Kiểm tra | Lệnh | Kỳ vọng |
|---|---|---|
| SQL | `psql` bootstrap | schema S1 xanh |
| Crypto | `cargo test -p petverse-crypto` | xanh |
| Tenant | `cargo test -p petverse-tenant` | xanh |
| Token | `cargo test -p petverse-token` | xanh |
| Auth | `cargo test -p petverse-auth` | 401/403/503 đúng |
| Wiring | `cargo test` 4 crates | xanh |
| Clippy | 4 crates | `-D warnings` sạch |

---

## Checkpoint Track B (C4-B)

| Kiểm tra | Lệnh | Kết quả |
|---|---|---|
| Backend tests | `cd pkgs/backend && cargo test --workspace` | xanh |
| Backend clippy | `cd pkgs/backend && cargo clippy --workspace --all-targets -- -D warnings` | sạch |
| Exporter DB integration | `DATABASE_URL=... cargo test -p data --test bundle_generate_pg` | xanh (active-only hosts/tenants, encrypted OIDC secrets, UI version/screens) |
| Benchmark | `cd pkgs/backend && cargo bench -p data --bench bundle_export` | ~25 µs cho 1 tenant, ~68 µs cho 10, ~530 µs cho 100 |
| Frontend | `npm test`, `npm run build`, `npm run bundle:check` | xanh |

---

## Mapping từ reference `Admin` (repo algorithm)

| Reference | Đích mới |
|---|---|
| `get_tenant_id/get_tenant_auth_config` | `TenantStore` + `TokenService` (typed; decrypt nội bộ) |
| `get_unencrypted_token* / put_unencrypted_token` | `TokenService` + `crypto::vault` (encrypt-at-rest) |
| `list_sites/insert_or_update_sites/get_full_path` | `TenantStore` sitemap/filemap (pha sau) |
| `ApiMap/TableMap/perform_api/read/write_rdbms` | **Bỏ** (ngoài scope Petverse) |
| `into_components` | **Bỏ** |

---

## Rủi ro Track A

| Rủi ro | Chặn |
|---|---|
| Migration lệch SQL bootstrap | Một nguồn SQL (`sql/postgres/*.sql`); test `migrate up` từ trống |
| Cycle role làm treo CTE | `UNION` (không `UNION ALL`) + depth cap trong query; test cycle |
| Secret plaintext lọt log/response | Không trả plaintext ở API/list; test grep |
| Dep crypto mới gây conflict | Chỉ `aes-gcm`, `rand`/`getrandom`, `base64`, `sha2`; workspace-wide |
| `sys_user.token_id` NOT NULL cũ | Migration nullable tại S1; không lưu plaintext |