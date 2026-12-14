#!/usr/bin/env bash
# Smoke test Đợt 3 (M1.6): boot backend (CSV source = good fixture),
# chờ warm-start/boot-refresh Ready, rồi kiểm tra REST + GraphQL (data +
# render) + webhook guard. Exit != 0 nếu bước nào sai.
#
# Chạy: bash scripts/smoke-dot3.sh
# Tuỳ chọn: PORT=18081 SOCK=/tmp/lc.sock bash scripts/smoke-dot3.sh
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/pkgs/backend/target/debug/backend}"
PORT="${PORT:-18081}"
TMP="$(mktemp -d)"
SOCK="${SOCK:-$TMP/api.sock}"
PID=""

cleanup() {
  [ -n "$PID" ] && kill "$PID" 2>/dev/null
  rm -rf "$TMP"
}
trap cleanup EXIT

fail() { echo "FAIL: $1" >&2; exit 1; }

[ -x "$BIN" ] || fail "binary not found: $BIN (cargo build -p cmds)"

mkdir -p "$TMP/data"
SHEETS_DIR="$ROOT/pkgs/backend/crates/features/data/tests/fixtures/sheets/good" \
BUNDLE_FILE="$ROOT/pkgs/backend/crates/models/bundle/tests/fixtures/bundle.json" \
DATA_DIR="$TMP/data" SHEET_SOURCE=csv REFRESH_SECRET_PETVERSE=smoke-secret \
PUBLIC_SOCK="$SOCK" PUBLIC_TCP="127.0.0.1:$PORT" \
  "$BIN" server >"$TMP/api.log" 2>&1 &
PID=$!

check() { # name, expected_status, actual_status
  if [ "$2" != "$3" ]; then
    echo "--- backend log ---" >&2; tail -20 "$TMP/api.log" >&2
    fail "$1: expected HTTP $2, got $3"
  fi
  echo "ok: $1 ($3)"
}

# Chờ boot refresh publish snapshot (tối đa ~10s).
ready=""
for _ in $(seq 1 20); do
  code=$(curl -s -o /dev/null -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/health" 2>/dev/null || true)
  if [ "$code" = "200" ]; then ready=1; break; fi
  sleep 0.5
done
[ -n "$ready" ] || { echo "--- backend log ---" >&2; tail -30 "$TMP/api.log" >&2; fail "tenant never became Ready"; }
echo "ok: tenant health ready"

code=$(curl -s -o /tmp/lc-products.json -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/products")
check "GET /v1/products" 200 "$code"
grep -q '"total":2' /tmp/lc-products.json || fail "products total != 2: $(cat /tmp/lc-products.json)"
echo "ok: products total=2"

code=$(curl -s -o /dev/null -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/filters")
check "GET /v1/filters" 200 "$code"

code=$(curl -s -o /tmp/lc-compare.json -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/compare?ids=prod_001")
check "GET /v1/compare" 200 "$code"
grep -q '"id":"prod_001"' /tmp/lc-compare.json || fail "compare missing prod_001"
echo "ok: compare returns prod_001"

code=$(curl -s -o /tmp/lc-gql.json -w "%{http_code}" -X POST -H 'Content-Type: application/json' \
  -d '{"query":"{ siteInfo { copyright } }"}' \
  "http://127.0.0.1:$PORT/api/petverse/v1/graphql")
check "POST GraphQL siteInfo" 200 "$code"
grep -q 'LazyCatPetverse' /tmp/lc-gql.json || fail "siteInfo copyright mismatch: $(cat /tmp/lc-gql.json)"
echo "ok: graphql siteInfo"

code=$(curl -s -o /tmp/lc-screen.json -w "%{http_code}" -X POST -H 'Content-Type: application/json' \
  -d '{"query":"query($id: ID!) { screen(id: $id) { id sections { component } } }","variables":{"id":"home"}}' \
  "http://127.0.0.1:$PORT/api/petverse/v1/graphql")
check "POST GraphQL screen(home)" 200 "$code"
grep -q 'SearchHero' /tmp/lc-screen.json || fail "screen home missing SearchHero: $(cat /tmp/lc-screen.json)"
echo "ok: graphql screen(home) via bundle ui"

# Product detail (P2): full shape incl. detail fields; unknown → 404.
code=$(curl -s -o /tmp/lc-product.json -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/product?id=prod_001")
check "GET /v1/product" 200 "$code"
grep -q '"ingredients":"Cơm gà; dầu cá"' /tmp/lc-product.json || fail "product detail ingredients mismatch: $(cat /tmp/lc-product.json)"
grep -q '"highlights":\["Bóng lông","da khỏe"\]' /tmp/lc-product.json || fail "product detail highlights mismatch: $(cat /tmp/lc-product.json)"
echo "ok: product detail fields"

code=$(curl -s -o /dev/null -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/product?id=nope")
check "GET /v1/product unknown" 404 "$code"

# Full-text search (M1.5b): q=royal matches both (prod_002 via brand).
code=$(curl -s -o /tmp/lc-search.json -w "%{http_code}" "http://127.0.0.1:$PORT/api/petverse/v1/search?q=royal")
check "GET /v1/search" 200 "$code"
grep -q '"total":2' /tmp/lc-search.json || fail "search total != 2: $(cat /tmp/lc-search.json)"
grep -q '"score":' /tmp/lc-search.json || fail "search missing score: $(cat /tmp/lc-search.json)"
echo "ok: search ranked total=2"

# ETag / 304 (M2.2): replay the products ETag → 304 empty body.
etag=$(curl -s -D - -o /dev/null "http://127.0.0.1:$PORT/api/petverse/v1/products" | tr -d '\r' | sed -n 's/^[Ee][Tt]ag: //p')
[ -n "$etag" ] || fail "products missing ETag header"
code=$(curl -s -o /tmp/lc-304.txt -w "%{http_code}" -H "If-None-Match: $etag" "http://127.0.0.1:$PORT/api/petverse/v1/products")
check "GET /v1/products If-None-Match" 304 "$code"
[ ! -s /tmp/lc-304.txt ] || fail "304 body not empty: $(cat /tmp/lc-304.txt)"
echo "ok: etag 304"

# Webhook without signature → 401.
code=$(curl -s -o /dev/null -w "%{http_code}" -X POST -H 'Content-Type: application/json' \
  -d '{"ping":1}' "http://127.0.0.1:$PORT/api/webhook/petverse")
check "POST webhook unsigned" 401 "$code"

echo "smoke-dot3: ALL OK"
