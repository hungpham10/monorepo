#!/usr/bin/env bash
# Smoke test device key auth (docs/13-device-auth.md): boot backend với
# DB_DSN + MASTER_KEY (Postgres đã apply sql/postgres/00,03,49,57),
# DEVICE_AUTH_ENFORCE=true, rồi:
#   unsigned price ingest → 401
#   enroll → admin approve (SQL, thay cho OIDC admin API) → poll → credential 0600
#   signed price ingest → không bị 401/403
#   rotate → key version 2, signed call vẫn qua
#   revoke → signed call bị 401
#
# Chạy:
#   DB_DSN=postgres://postgres:postgres@127.0.0.1:55432/lazycat \
#   MASTER_KEY=0123456789abcdef0123456789abcdef \
#     bash scripts/smoke-device.sh
# Tuỳ chọn: PORT=18083 SOCK=/tmp/lc-device.sock PSQL=psql bash scripts/smoke-device.sh
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/pkgs/backend/target/debug/backend}"
PORT="${PORT:-18083}"
TMP="$(mktemp -d)"
SOCK="${SOCK:-$TMP/api.sock}"
ADMIN_SOCK="${ADMIN_SOCK:-$TMP/admin.sock}"
CRED="$TMP/device.json"
PID=""
ENROLL_PID=""
PSQL="${PSQL:-psql}"

cleanup() {
  [ -n "$ENROLL_PID" ] && kill "$ENROLL_PID" 2>/dev/null
  [ -n "$PID" ] && kill "$PID" 2>/dev/null
  rm -rf "$TMP"
}
trap cleanup EXIT

fail() {
  echo "FAIL: $1" >&2
  [ -f "$TMP/api.log" ] && { echo "--- backend log ---" >&2; tail -20 "$TMP/api.log" >&2; }
  [ -f "$TMP/enroll.log" ] && { echo "--- enroll log ---" >&2; tail -20 "$TMP/enroll.log" >&2; }
  exit 1
}

check() { # name expected actual
  if [ "$2" != "$3" ]; then fail "$1: expected $2, got $3"; fi
  echo "ok: $1 ($3)"
}

[ -x "$BIN" ] || fail "binary not found: $BIN (cargo build -p cmds)"
DB_DSN="${DB_DSN:-${DATABASE_URL:-}}"
[ -n "$DB_DSN" ] || fail "DB_DSN is required"
[ -n "${MASTER_KEY:-}" ] || fail "MASTER_KEY is required"
command -v "$PSQL" >/dev/null 2>&1 || fail "$PSQL not found (needed to approve/revoke for this smoke; set PSQL=...)"

sql() { "$PSQL" "$DB_DSN" -v ON_ERROR_STOP=1 -qAt -c "$1"; }

mkdir -p "$TMP/data"
DB_DSN="$DB_DSN" MASTER_KEY="$MASTER_KEY" \
BUNDLE_FILE="$ROOT/pkgs/backend/crates/models/bundle/tests/fixtures/bundle.json" \
DATA_DIR="$TMP/data" SHEET_SOURCE=db DEVICE_AUTH_ENFORCE=true \
DEVICE_PAIR_TTL_SECS=120 \
PUBLIC_SOCK="$SOCK" PUBLIC_TCP="127.0.0.1:$PORT" ADMIN_SOCK="$ADMIN_SOCK" \
  "$BIN" server >"$TMP/api.log" 2>&1 &
PID=$!

up=""
for _ in $(seq 1 30); do
  code=$(curl -s -o /dev/null -w "%{http_code}" "http://127.0.0.1:$PORT/healthz" 2>/dev/null || true)
  if [ "$code" = "200" ]; then up=1; break; fi
  sleep 0.5
done
[ -n "$up" ] || fail "backend never came up"
echo "ok: backend up"

TENANT_ID="${TENANT_ID:-2}"
PRICE_PATH="${PRICE_PATH:-/api/petverse/v2/investing/stores/SJC/products/gold-9999/price}"
PRICE_BODY='{"buy":100,"sell":101}'

# 1. Enforce: unsigned request bị chặn.
code=$(curl -s -o "$TMP/unsigned.json" -w "%{http_code}" -X POST \
  -H 'Content-Type: application/json' --data-binary "$PRICE_BODY" \
  "http://127.0.0.1:$PORT$PRICE_PATH")
check "unsigned price ingest rejected" 401 "$code"

# 2. Enrollment (chạy nền vì CLI poll tới khi được duyệt).
LAZYCAT_DEVICE_FILE="$CRED" "$BIN" device enroll \
  --server "http://127.0.0.1:$PORT" --name "smoke-device-$$" --interval 1 \
  >"$TMP/enroll.log" 2>&1 &
ENROLL_PID=$!

USER_CODE=""
for _ in $(seq 1 40); do
  USER_CODE=$(sed -n 's/.*user_code: \([A-Z0-9]*\).*/\1/p' "$TMP/enroll.log" | head -1)
  [ -n "$USER_CODE" ] && break
  kill -0 "$ENROLL_PID" 2>/dev/null || break
  sleep 0.25
done
[ -n "$USER_CODE" ] || fail "enroll did not print user_code"
echo "ok: pair started (user_code=$USER_CODE)"

# 3. Admin approve. Smoke dùng SQL trực tiếp để không cần dựng IdP; production
#    dùng POST /api/admin/v1/devices/pair/approve (OIDC + device:write).
sql "UPDATE sys_device_pair SET status='approved', tenant_id=$TENANT_ID, scopes='[\"price:write\"]'::jsonb, approved_by='smoke-device', approved_at=CURRENT_TIMESTAMP WHERE user_code='$USER_CODE';" >/dev/null
echo "ok: pairing approved (tenant $TENANT_ID, scope price:write)"

wait "$ENROLL_PID"; enroll_rc=$?
ENROLL_PID=""
[ "$enroll_rc" -eq 0 ] || fail "device enroll exited $enroll_rc"
[ -f "$CRED" ] || fail "credential file missing"
mode=$(stat -f '%Lp' "$CRED" 2>/dev/null || stat -c '%a' "$CRED")
check "credential mode" 600 "$mode"
DEVICE_ID=$(sed -n 's/.*"device_id": "\([^"]*\)".*/\1/p' "$CRED" | head -1)
[ -n "$DEVICE_ID" ] || fail "no device_id in credential"
echo "ok: enrolled device=$DEVICE_ID"

# 4. Status in ra active.
status_out=$(LAZYCAT_DEVICE_FILE="$CRED" "$BIN" device status)
printf '%s\n' "$status_out" | grep -q 'state     : active' || fail "status not active: $status_out"
echo "ok: status active"

# 5. Signed price ingest: chữ ký hợp lệ nên không bị 401/403 (404 nếu
#    store/product chưa có trong DB — auth đã qua).
call_price() {
  LAZYCAT_DEVICE_FILE="$CRED" "$BIN" device call \
    --method POST --path "$PRICE_PATH" --body "$PRICE_BODY" 2>"$TMP/call.err"
}
out=$(call_price) || { cat "$TMP/call.err" >&2; fail "signed call failed"; }
code=$(printf '%s\n' "$out" | head -1)
case "$code" in
  200|404) echo "ok: signed price ingest passed auth ($code)" ;;
  *) fail "signed price ingest unexpected status $code: $out" ;;
esac

# 6. Rotate lên key version 2.
LAZYCAT_DEVICE_FILE="$CRED" "$BIN" device rotate >"$TMP/rotate.log" 2>&1 \
  || { cat "$TMP/rotate.log" >&2; fail "rotate failed"; }
grep -q 'key version 2' "$TMP/rotate.log" || fail "rotate output: $(cat "$TMP/rotate.log")"
echo "ok: rotated to key version 2"

out=$(call_price) || { cat "$TMP/call.err" >&2; fail "post-rotate signed call failed"; }
code=$(printf '%s\n' "$out" | head -1)
case "$code" in
  200|404) echo "ok: post-rotate signed call passed auth ($code)" ;;
  *) fail "post-rotate call unexpected status $code: $out" ;;
esac

# 7. Revoke (production: DELETE /api/admin/v1/devices/{id}) → bị từ chối ngay.
sql "UPDATE sys_device SET status='revoked' WHERE id='$DEVICE_ID'; UPDATE sys_device_key SET status='revoked' WHERE device_id='$DEVICE_ID';" >/dev/null
out=$(call_price 2>"$TMP/call.err" || true)
code=$(printf '%s\n' "$out" | head -1)
check "revoked device rejected" 401 "$code"
printf '%s\n' "$out" | grep -q 'revoked' || fail "expected revoked error, got: $out"
echo "ok: revoked error surfaced"

# Dọn dữ liệu test.
sql "DELETE FROM sys_device WHERE id='$DEVICE_ID';" >/dev/null 2>&1 || true

echo "smoke-device: ALL OK"
