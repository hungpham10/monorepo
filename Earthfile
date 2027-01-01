VERSION 0.8

# =============================================================================
# Lazy Cat Petverse — monoserver image (nginx + backend + astro + alloy)
# Build:  earthly +image
# Push:   earthly +image --push --IMAGE_NAME=ghcr.io/<owner>/<repo>
#
# Mirrors opsense-rs/Earthfile:serve pattern - single fat OpenResty image with
# lua-resty modules cloned directly. No separate lualib stage, no cjson build.
# Uses entrypoint.sh + supervisord like opsense.
# =============================================================================

# -----------------------------------------------------------------------------
# Multi-platform release: both supported architectures in one manifest list.
#
# BẪY THÔNG TIN: Earthly 0.8 KHÔNG hỗ trợ `--platform a,b` trên command line; phải
# dùng `BUILD --platform ... --platform ... +target` trong Earthfile (như
# opsense-rs Earthfile `multi`).
#
# Vì sao build 2 luồng rồi gộp:
#   - Build Rust BÊN TRONG mỗi per-platform run (như `image` cũ) ⇒ arm64 chạy
#     bằng QEMU emulation trên runner x86 ⇒ cargo build --release rất chậm
#     (đo trên v1.0.6: amd64 36 phút, arm64 246 phút), kéo theo cả astro build.
#   - Vì vậy CI (job `build-backend`, matrix x86_64/aarch64) build cả hai target
#     trên runner x86: x86_64 native, aarch64 qua `cargo zigbuild` (zig cross-link,
#     không QEMU — giống opsense-rs/image.yml). Artifact được stage vào
#     `binaries/<arch>/`; `build-binaries` chọn đúng bộ theo `uname -m` nên mỗi
#     platform lấy đúng binary. `+release` chỉ còn lắp image fat (copy binary +
#     build astro + alloy) cho 2 arch rồi push MỘT multi-arch manifest list dưới
#     MỘT tag (giống opsense-rs `multi`).
# -----------------------------------------------------------------------------
release:
    BUILD --platform=linux/amd64 --platform=linux/arm64 +image

# -----------------------------------------------------------------------------
# Stage 1: build backend Rust (release) — prebuilt từ CI, fallback local build.
#
# Kiến trúc giống opsense-rs: CI build cả 2 target trên runner x86 (aarch64 bằng
# `cargo zigbuild`, không QEMU) và stage artifact vào `binaries/<arch>/`
# (x86_64 / aarch64); Earthly tự chọn đúng arch qua `uname -m`.
# Nếu KHÔNG có prebuilt (build local/dev) thì fallback về cargo build trong
# container (host-native) — vẫn đúng nhưng chậm, chỉ dùng cho local.
# -----------------------------------------------------------------------------
build-binaries:
    FROM rust:1.94-slim-bookworm

    WORKDIR /build

    # 1. Binary prebuilt từ CI (x86_64 native, aarch64 cross qua zigbuild) nếu có.
    #    CI stage `binaries/<arch>/` vào build context trước khi gọi Earthly;
    #    không có (build local/dev) thì `--if-exists` không fail → fallback.
    COPY --if-exists binaries/ /src/bin/
    # 2. Source cho fallback build (dev/local).
    COPY pkgs/backend/Cargo.toml pkgs/backend/Cargo.lock ./
    COPY pkgs/backend/crates ./crates

    RUN sh -c '\
      mkdir -p /out && \
      ARCH="$(uname -m)" && \
      echo "=== Platform arch: ${ARCH} ===" && \
      if [ -f "/src/bin/${ARCH}/backend" ]; then \
        echo "--> Found host pre-built binaries for ${ARCH}!"; \
        cp /src/bin/${ARCH}/backend /out/; \
      else \
        echo "--> Pre-built binaries not found! Fallback to Cargo build inside Earthly (host native)..."; \
        apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends build-essential pkg-config libssl-dev && apt-get clean && rm -rf /var/lib/apt/lists/* && \
        cargo build --release --locked -p cmds && \
        cp target/release/backend /out/; \
      fi && \
      echo "=== Final artifacts in /out ===" && \
      ls -la /out/'

    SAVE ARTIFACT /out/backend AS LOCAL build/backend

# -----------------------------------------------------------------------------
# Stage 2: build frontend Astro SSR (node adapter standalone)
# -----------------------------------------------------------------------------
frontend:
    FROM node:22-bookworm-slim
    # Build-time env: PUBLIC_USE_MOCK=false để Vite KHÔNG loại nhánh gọi API thật
    # (mặc định true → bundle chỉ có mock); INTERNAL_GRAPHQL_URL base-only
    # (không slug, không path) — qua nginx :80 (docs/architecture.md §3).
    ARG PUBLIC_USE_MOCK=false
    ARG INTERNAL_GRAPHQL_URL=http://127.0.0.1:80
    WORKDIR /build
    COPY pkgs/frontend/package.json pkgs/frontend/package-lock.json ./
    RUN npm ci
    COPY pkgs/frontend .
    RUN PUBLIC_USE_MOCK=$PUBLIC_USE_MOCK INTERNAL_GRAPHQL_URL=$INTERNAL_GRAPHQL_URL npm run build
    SAVE ARTIFACT dist AS LOCAL build/astro-dist
    SAVE ARTIFACT node_modules AS LOCAL build/astro-node-modules
    # node binary dùng lại cho runtime image (không cần cài nodejs lần nữa)
    SAVE ARTIFACT /usr/local/bin/node AS LOCAL build/node

# -----------------------------------------------------------------------------
# Stage 3: runtime image (fat OpenResty + supervisor + backend + astro + alloy)
# Mirrors opsense-rs/Earthfile `serve`: uses fat base openresty:1.27.1.2-4-bookworm-fat
# which ships cjson.so. Clone lua-resty modules directly into /usr/local/openresty/lualib/resty/
# No luarocks, no separate lualib stage, no cjson.so copy needed.
# Uses entrypoint.sh + supervisord like opsense.
# -----------------------------------------------------------------------------
image:
    ARG IMAGE_NAME=monorepo
    ARG IMAGE_TAG=latest
    # Fat base: prebuilt cjson.so + lua-resty core modules; arm64+amd64.
    FROM openresty/openresty:1.27.1.2-4-bookworm-fat

    # Runtime deps: supervisor, curl, alloy (grafana), git (for cloning lua-resty modules), gettext-base (for envsubst)
    RUN apt-get update && \
        DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
            supervisor curl ca-certificates gnupg wget git gettext-base && \
        mkdir -p /etc/apt/keyrings && \
        wget -q -O - https://apt.grafana.com/gpg.key | gpg --dearmor -o /etc/apt/keyrings/grafana.gpg && \
        echo "deb [signed-by=/etc/apt/keyrings/grafana.gpg] https://apt.grafana.com stable main" > /etc/apt/sources.list.d/grafana.list && \
        apt-get update && apt-get install -y --no-install-recommends alloy && \
        apt-get clean && rm -rf /var/lib/apt/lists/*

    # SOPS binary: entrypoint (release.sh) giải mã /app/secrets/secrets.prod.enc.yaml
    # bằng `sops -d` khi có SOPS_AGE_KEY_CONTENT — thiếu binary này thì decrypt fail.
    RUN SOPS_ARCH="$(case "$(uname -m)" in x86_64) echo amd64;; aarch64) echo arm64;; *) echo "$(uname -m)";; esac)" && \
        curl -fsSL -o /usr/local/bin/sops "https://github.com/getsops/sops/releases/download/v3.13.3/sops-v3.13.3.linux.${SOPS_ARCH}" && \
        chmod +x /usr/local/bin/sops && sops --version

    # Lua-resty modules — clone directly into fat image's lualib (opsense pattern)
    RUN cd /tmp && \
        git clone --depth 1 https://github.com/zmartzone/lua-resty-openidc.git && \
        cp -av lua-resty-openidc/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-openidc && \
        git clone --depth 1 https://github.com/fffonion/lua-resty-openssl.git && \
        cp -av lua-resty-openssl/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-openssl && \
        git clone --depth 1 https://github.com/anvouk/lua-resty-jwt-verification.git && \
        cp -av lua-resty-jwt-verification/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-jwt-verification && \
        git clone --depth 1 https://github.com/jkeys089/lua-resty-hmac.git && \
        cp -av lua-resty-hmac/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-hmac && \
        git clone --depth 1 https://github.com/cdbattags/lua-resty-jwt.git && \
        cp -av lua-resty-jwt/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-jwt && \
        git clone --depth 1 https://github.com/bungle/lua-resty-session.git && \
        cp -av lua-resty-session/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-session && \
        git clone --depth 1 https://github.com/ledgetech/lua-resty-http.git && \
        cp -av lua-resty-http/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-http && \
        git clone --depth 1 https://github.com/hamishforbes/lua-ffi-zlib.git && \
        cp -av lua-ffi-zlib/lib/ffi-zlib.lua /usr/local/openresty/lualib/ && \
        rm -rf lua-ffi-zlib && \
        git clone --depth 1 https://github.com/openresty/lua-resty-redis.git && \
        cp -av lua-resty-redis/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-redis

    # Create nginx user and directories (opsense pattern)
    RUN useradd nginx && \
        mkdir -p /var/log/nginx /var/run/backend /app/secrets && \
        chown -R nginx:nginx /var/log/nginx && \
        chmod 755 /var/run/backend

    # binary backend
    COPY +build-binaries/backend /usr/local/bin/backend
    RUN chmod +x /usr/local/bin/backend

    # astro SSR (dist + node_modules + node binary)
    COPY +frontend/dist /app/astro/dist
    COPY +frontend/node_modules /app/astro/node_modules
    COPY +frontend/node /usr/local/bin/node

    # nginx configs — mirrors opsense structure:
    # - http.conf → nginx.conf
    # - http.d/www.conf → http.d/default.conf (server blocks, public :80 (health/metrics/status cùng port))
    # - map/ → map.d/
    # - vhost/ → http.d/vhost/
    COPY conf/nginx/http.conf /usr/local/openresty/nginx/conf/nginx.conf
    # Server blocks live in http.d/www.conf (single source): public :80
    # wildcard block + health/metrics/status trên cùng :80.
    # Copied to default.conf so http.conf's `include http.d/*.conf` picks it
    # up under the opsense-style filename without duplicating the file.
    COPY conf/nginx/http.d/www.conf /usr/local/openresty/nginx/conf/http.d/default.conf
    COPY conf/nginx/map/ /usr/local/openresty/nginx/conf/map.d/
    COPY conf/nginx/vhost/ /usr/local/openresty/nginx/conf/http.d/vhost/
    RUN mkdir -p /var/cache/nginx /var/run/nginx \
     && chown www-data:www-data /var/cache/nginx

    # nginx workers must connect to /var/run/backend.sock, which the backend
    # chowns to nginx:nginx 0660. Run workers as nginx (uid 1000) so the
    # socket owner and the connecting user are the same account.
    RUN sed -i 's/^user  www-data;/user  nginx;/' \
          /usr/local/openresty/nginx/conf/nginx.conf \
     && grep -n '^user' /usr/local/openresty/nginx/conf/nginx.conf

    # Verify: nginx config is valid and lua modules load
    RUN /usr/local/openresty/nginx/sbin/nginx -t

    # bundle.json KHÔNG copy từ fixture vào image: backend tự sinh nó từ
    # Postgres ở lần start đầu (trước khi bind socket), astro chỉ chạy sau khi
    # backend ready. /var/lib/lazycat là volume ở deploy, nên file này
    # tồn tại bền across restart khi đã có DATABASE_URL.

    # Helper scripts + entrypoint (opsense pattern)
    COPY scripts/nginx.sh /app/nginx.sh
    COPY scripts/alloy.sh /app/alloy.sh
    COPY scripts/astro.sh /app/astro.sh
    COPY scripts/release.sh /app/entrypoint.sh
    RUN chmod +x /app/*.sh

    # supervisor + alloy configs (opsense uses supervisord.conf with app/nginx/alloy)
    COPY conf/supervisord.conf /etc/supervisor/conf.d/lazycat.conf
    COPY conf/alloy/ /etc/alloy/

    # runtime dirs (nginx cache, logs, data)
    RUN mkdir -p /var/log/lazycat \
                 /var/lib/lazycat \
                 /var/log/supervisor

    EXPOSE 80

    # Liveness: nginx :80 → backend /healthz (không phụ thuộc tenant/astro)
    HEALTHCHECK --interval=30s --timeout=5s --retries=3 \
        CMD curl -fsS http://127.0.0.1:80/healthz || exit 1

    ENTRYPOINT ["/app/entrypoint.sh", "/usr/bin/supervisord", "-n"]

    SAVE IMAGE --push $IMAGE_NAME:$IMAGE_TAG
