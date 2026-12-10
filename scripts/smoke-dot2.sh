#!/usr/bin/env bash
# Smoke test Đợt 2 (A3.3): khởi động lazycat-api trên UDS + TCP loopback,
# kiểm tra /healthz (cả hai socket), tenant health 503 (chưa Snapshot),
# feedback POST 202 + JSONL. Exit != 0 nếu bất kỳ bước nào sai.
#
# Chạy: bash scripts/smoke-dot2.sh
# Tuỳ chọn: PORT=18080 SOCK=/tmp/lc.sock bash scripts/smoke-dot2.sh
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/pkgs/backend/target/debug/lazycat-api}"
PORT="${PORT:-18080}"
TMP="$(mktemp -d)"
SOCK="${SOCK:-$TMP/api.sock}"
PID=""

cleanup() {
  [ -n "$PID" ] && kill "$PID" 2>/dev/null
  rm -rf "$TMP"
}
trap cleanup EXIT

fail() { echo "FAIL: $1" >&2; exit 1; }

[ -x "$BIN" ] || fail "binary not found: $BIN (cargo build -p api)"

mkdir -p "$TMP/data"
BUNDLE_FILE="$ROOT/pkgs/backend/crates/models/bundle/tests/fixtures/bundle.json" \
DATA_DIR="$TMP/data" PUBLIC_SOCK="$SOCK" PUBLIC_TCP="127.0.0.1:$PORT" \
  "$BIN" >"$TMP/api.log" 2>&1 &
PID=$!

# Chờ listener lên (tối đa ~5s)
for _ in 1 2 3 4 5 6 7 8 9 10; do
  curl -s -o /dev/null "http://127.0.0.1:$PORT/healthz" && break
  sleep 0.5
done

check() { # name, expected_status, actual_status
  if [ "$2" != "$3" ]; then fail "$1: expected HTTP $2, got $3"; fi
  echo "ok: $1 ($3)"
}

code=$(curl -s -o /dev/null -w "%{http_code}" "http://127.0.0.1:$PORT/healthz")
check "healthz TCP" 200 "$code"

code=$(curl -s -o /dev/null -w "%{http_code}" --unix-socket "$SOCK" http://localhost/healthz)
check "healthz UDS" 200 "$code"

code=$(curl -s -o /dev/null -w "%{http_code}" --unix-socket "$SOCK" http://localhost/api/petverse/v1/health)
check "tenant health (not ready)" 503 "$code"

code=$(curl -s -o /dev/null -w "%{http_code}" -X POST -H 'Content-Type: application/json' \
  -d '{"message":"smoke","product_name":"check"}' \
  "http://127.0.0.1:$PORT/api/petverse/v1/feedback")
check "feedback POST" 202 "$code"

[ -s "$TMP/data/feedback/petverse.jsonl" ] || fail "feedback JSONL missing/empty"
echo "ok: feedback jsonl written"

code=$(curl -s -o /dev/null -w "%{http_code}" "http://127.0.0.1:$PORT/metrics")
check "metrics TCP" 200 "$code"

echo "smoke-dot2: ALL OK"
