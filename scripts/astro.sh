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

# SSR gọi API/GraphQL nội bộ qua nginx bằng public hostname của tenant (để
# nginx resolve Host → tenant). Trong container, hostname tenant không có
# trong DNS → mỗi fetch chờ resolve (1.5–10s) rồi timeout/fallback. Trỏ các
# host trong bundle về loopback để fetch đi thẳng 127.0.0.1:80, vẫn giữ Host
# header của tenant. Chạy lại khi thêm host mới (restart container).
if [ -w /etc/hosts ]; then
    if ! /usr/local/bin/node -e '
      const fs = require("fs");
      const bundle = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
      const hosts = Object.keys(bundle.hosts || {}).filter((h) => /^[a-z0-9.-]+$/i.test(h));
      const hostsPath = "/etc/hosts";
      const current = fs.readFileSync(hostsPath, "utf8");
      const known = new Set(
        current.split(/\r?\n/).flatMap((line) => {
          const parts = line.trim().split(/\s+/);
          return parts.length > 1 ? parts.slice(1) : [];
        }),
      );
      const missing = hosts.filter((h) => !known.has(h));
      if (missing.length > 0) {
        const nl = current.endsWith("\n") ? "" : "\n";
        fs.appendFileSync(hostsPath, `${nl}${missing.map((h) => `127.0.0.1 ${h}`).join("\n")}\n`);
        console.log(`[astro] mapped bundle hosts to loopback: ${missing.join(", ")}`);
      }
    ' "$BUNDLE" 2>/dev/null; then
        echo "[astro] WARN: could not map bundle hosts to /etc/hosts" >&2
    fi
fi

echo "[astro] starting SSR on ${HOST:-127.0.0.1}:${PORT:-4321}"
exec node /app/astro/dist/server/entry.mjs