#!/usr/bin/env bash
# Smoke test ingest (DB-truth, docs/08 §3.8): boot backend với
# SHEET_SOURCE=db + DB_DSN (Postgres phải đã apply
# sql/postgres/06-create-search-storage.sql), đẩy catalog qua chunked
# ingest API bằng HMAC, kiểm tra publish + health + /v1/products.
# Exit != 0 nếu bước nào sai.
#
# Chạy:
#   DB_DSN=postgres://postgres:test@127.0.0.1:55439/lazycat \
#     bash scripts/smoke-ingest.sh
# DATABASE_URL được chấp nhận như fallback cũ.
# Tuỳ chọn: PORT=18082 SOCK=/tmp/lc-ingest.sock bash scripts/smoke-ingest.sh
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/pkgs/backend/target/debug/backend}"
PORT="${PORT:-18082}"
TMP="$(mktemp -d)"
SOCK="${SOCK:-$TMP/api.sock}"
PID=""
SECRET="smoke-ingest-secret"

cleanup() {
  [ -n "$PID" ] && kill "$PID" 2>/dev/null
  rm -rf "$TMP"
}
trap cleanup EXIT

fail() { echo "FAIL: $1" >&2; exit 1; }

[ -x "$BIN" ] || fail "binary not found: $BIN (cargo build -p cmds)"
DB_DSN="${DB_DSN:-${DATABASE_URL:-}}"
[ -n "$DB_DSN" ] || fail "DB_DSN is required (Postgres with sql/postgres/06 applied)"

# HMAC-SHA256 hex over the exact request body (openssl/libressl dgst).
sign() { # body -> "sha256=<hex>"
  printf '%s' "$1" | openssl dgst -sha256 -hmac "$SECRET" 2>/dev/null | awk '{print $NF}'
}

# signed METHOD PATH BODY outfile -> http status
call() {
  local method="$1" path="$2" body="$3" out="$4"
  local sig ts
  sig="sha256=$(sign "$body")"
  ts=$(date +%s)
  curl -s -o "$out" -w "%{http_code}" -X "$method" \
    -H "X-Signature: $sig" -H "X-Timestamp: $ts" -H 'Content-Type: application/json' \
    --data-binary "$body" \
    "http://127.0.0.1:$PORT$path"
}

check() { # name, expected_status, actual_status
  if [ "$2" != "$3" ]; then
    echo "--- backend log ---" >&2; tail -20 "$TMP/api.log" >&2
    fail "$1: expected HTTP $2, got $3"
  fi
  echo "ok: $1 ($3)"
}

mkdir -p "$TMP/data"
DB_DSN="$DB_DSN" \
BUNDLE_FILE="$ROOT/pkgs/backend/crates/models/bundle/tests/fixtures/bundle.json" \
DATA_DIR="$TMP/data" SHEET_SOURCE=db INGEST_SECRET_PETVERSE="$SECRET" \
PUBLIC_SOCK="$SOCK" PUBLIC_TCP="127.0.0.1:$PORT" \
  "$BIN" server >"$TMP/api.log" 2>&1 &
PID=$!

# Chờ listener lên (health 503 NotReady là bình thường trước publish đầu).
up=""
for _ in $(seq 1 20); do
  code=$(curl -s -o /dev/null -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/health" 2>/dev/null || true)
  if [ "$code" = "503" ] || [ "$code" = "200" ]; then up=1; break; fi
  sleep 0.5
done
[ -n "$up" ] || { echo "--- backend log ---" >&2; tail -30 "$TMP/api.log" >&2; fail "backend never came up"; }
echo "ok: backend up (health=$code)"

BASE="/api/petverse/v1/ingest"

# Unsigned create → 401.
code=$(curl -s -o /dev/null -w "%{http_code}" -X POST -H 'Content-Type: application/json' \
  -d '{}' "http://127.0.0.1:$PORT$BASE/batches")
check "POST ingest unsigned" 401 "$code"

# Open batch.
code=$(call POST "$BASE/batches" '{"source_label":"smoke-ingest"}' "$TMP/create.json")
check "POST ingest/batches" 201 "$code"
BATCH=$(sed -n 's/.*"batch_id":"\([^"]*\)".*/\1/p' "$TMP/create.json")
[ -n "$BATCH" ] || fail "no batch_id in: $(cat "$TMP/create.json")"
echo "ok: batch=$BATCH"

# Push products chunk 0.
body='{"chunk":0,"values":[["id","name","product_type","life_stage","price","protein","moisture","carb"],["prod_001","Cat Food","dry","adult","~ 100.000đ","30","10","20"],["prod_002","Dog Food","wet","adult","~ 80.000đ","25","12","15"]]}'
code=$(call PUT "$BASE/batches/$BATCH/tabs/products" "$body" "$TMP/append.json")
check "PUT tabs/products chunk0" 200 "$code"
grep -q '"rows":2' "$TMP/append.json" || fail "expected rows=2: $(cat "$TMP/append.json")"
echo "ok: appended 2 product rows"

# Idempotent retry of the same chunk.
code=$(call PUT "$BASE/batches/$BATCH/tabs/products" "$body" "$TMP/append2.json")
check "PUT tabs/products chunk0 retry" 200 "$code"

# Push site chunk 0.
body='{"chunk":0,"values":[["key","value"],["copyright","© smoke-ingest"]]}'
code=$(call PUT "$BASE/batches/$BATCH/tabs/site" "$body" "$TMP/append.json")
check "PUT tabs/site chunk0" 200 "$code"

# Validate (no publish).
code=$(call POST "$BASE/batches/$BATCH/validate" '' "$TMP/validate.json")
check "POST validate" 200 "$code"
grep -q '"ok":true' "$TMP/validate.json" || fail "validate not ok: $(cat "$TMP/validate.json")"
echo "ok: validate ok=true"

# Publish.
code=$(call POST "$BASE/batches/$BATCH/publish" '' "$TMP/publish.json")
check "POST publish" 200 "$code"
grep -q '"data_version":"[0-9a-f]\{64\}"' "$TMP/publish.json" || fail "data_version shape: $(cat "$TMP/publish.json")"
echo "ok: published $(sed -n 's/.*"data_version":"\([^"]*\)".*/\1/p' "$TMP/publish.json" | cut -c1-12)…"

# Health reflects ingest.
code=$(curl -s -o "$TMP/health.json" -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/health")
check "GET /v1/health" 200 "$code"
grep -q '"last_ingest_at":"' "$TMP/health.json" || fail "last_ingest_at missing: $(cat "$TMP/health.json")"
echo "ok: health last_ingest_at set"

# Catalog served from the ingest publish.
code=$(curl -s -o "$TMP/products.json" -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/products")
check "GET /v1/products" 200 "$code"
grep -q '"id":"prod_001"' "$TMP/products.json" || fail "prod_001 missing: $(cat "$TMP/products.json")"
echo "ok: products served prod_001"

# Bad batch: duplicate id → publish 422, then abort 204.
code=$(call POST "$BASE/batches" '{}' "$TMP/create2.json")
check "POST ingest/batches (bad)" 201 "$code"
BAD=$(sed -n 's/.*"batch_id":"\([^"]*\)".*/\1/p' "$TMP/create2.json")
body='{"chunk":0,"values":[["id","name","product_type","life_stage"],["prod_001","A","dry","adult"],["prod_001","B","dry","adult"]]}'
code=$(call PUT "$BASE/batches/$BAD/tabs/products" "$body" "$TMP/append.json")
check "PUT bad tabs/products" 200 "$code"
code=$(call POST "$BASE/batches/$BAD/publish" '' "$TMP/publish2.json")
check "POST publish (critical rows)" 422 "$code"
code=$(call DELETE "$BASE/batches/$BAD" '' "$TMP/abort.json")
check "DELETE bad batch" 204 "$code"

echo "smoke-ingest: ALL OK"
