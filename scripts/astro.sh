#!/bin/bash
# Astro launcher: wait until backend is ready (socket + /healthz) and the
# bundle generated on backend first start is valid, then exec the Astro SSR
# server. supervisord runs this as [program:astro] so a crash in Astro is
# restarted without re-running the one-off bundle generation.
set -u

SOCK="${BACKEND_SOCK:-/var/run/backend.sock}"
BUNDLE="${BUNDLE_FILE:-/var/lib/lazycat/bundle.json}"
TIMEOUT="${ASTRO_WAIT_TIMEOUT:-120}"

wait_for() {
    local desc=$1
    local shift_once=$#
    local deadline=$((SECONDS + TIMEOUT))
    while [ "$SECONDS" -lt "$deadline" ]; do
        if eval "$1"; then
            echo "[astro] ready: $desc"
            return 0
        fi
        sleep 2
    done
    echo "[astro] ERROR: timed out after ${TIMEOUT}s waiting for $desc" >&2
    return 1
}

wait_for '[[ -S "$SOCK" ]]' || exit 1
wait_for 'curl -fsS --unix-socket "$SOCK" http://localhost/healthz >/dev/null 2>&1' || exit 1
wait_for '[[ -s "$BUNDLE" ]]' || exit 1

# Astro reads BUNDLE_FILE at startup via fs; ensure it is valid JSON before
# the first request so a partial write cannot 404 every page.
if ! /usr/local/bin/node -e 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))' "$BUNDLE" 2>/dev/null; then
    echo "[astro] ERROR: $BUNDLE is not valid JSON" >&2
    exit 1
fi

echo "[astro] starting SSR on ${HOST:-127.0.0.1}:${PORT:-4321}"
exec node /app/astro/dist/server/entry.mjs