VERSION 0.8

# =============================================================================
# Lazy Cat Petverse — monoserver image (nginx + lazycat-api + astro + alloy)
# Build:  earthly +image
# Push:   earthly +image --push --IMAGE_NAME=ghcr.io/<owner>/lazycat-monoserver
# =============================================================================

# -----------------------------------------------------------------------------
# Stage 1: build backend Rust (release)
# -----------------------------------------------------------------------------
backend:
    FROM rust:1-slim-bookworm
    WORKDIR /build
    COPY pkgs/backend/Cargo.toml pkgs/backend/Cargo.lock ./
    COPY pkgs/backend/crates ./crates
    RUN cargo build --release --locked -p api
    SAVE ARTIFACT target/release/lazycat-api AS LOCAL build/lazycat-api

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
# Stage 2b: build Lua libraries (vendored plain-Lua files + luarocks for cjson)
# -----------------------------------------------------------------------------
lualib:
    FROM openresty/openresty:1.31.9.1-1-bookworm-fat
    RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates build-essential \
     && rm -rf /var/lib/apt/lists/*
    WORKDIR /src
    # Tag-pinned clones to match openidc 1.9.4 rockspec:
    # lua-resty-session == 4.3.0-1, lua-resty-jwt >= 0.4.0, lua-resty-openssl >= 1.8.0
    RUN git clone --depth 1 -b v1.9.4        https://github.com/zmartzone/lua-resty-openidc.git \
     && git clone --depth 1 -b v4.3.0        https://github.com/bungle/lua-resty-session.git \
     && git clone --depth 1 -b v0.4.0        https://github.com/cdbattags/lua-resty-jwt.git \
     && git clone --depth 1                  https://github.com/ledgetech/lua-resty-http.git \
     && git clone --depth 1                  https://github.com/fffonion/lua-resty-openssl.git \
     && git clone --depth 1                  https://github.com/hamishforbes/lua-ffi-zlib.git
    # Install lua-cjson via luarocks (more reliable than building from source)
    RUN luarocks install lua-cjson
    RUN mkdir -p /out/resty \
     && cp -a lua-resty-openidc/lib/resty/openidc.lua         /out/resty/ \
     && cp -a lua-resty-session/lib/resty/session.lua         /out/resty/ \
     && cp -a lua-resty-session/lib/resty/session            /out/resty/session \
     && cp -a lua-resty-jwt/lib/resty/jwt.lua                 /out/resty/ \
     && cp -a lua-resty-jwt/lib/resty/jwt                    /out/resty/jwt \
     && cp -a lua-resty-jwt/lib/resty/evp.lua                 /out/resty/ \
     && cp -a lua-resty-http/lib/resty/http.lua               /out/resty/ \
     && cp -a lua-resty-http/lib/resty/http_*.lua             /out/resty/ \
     && cp -a lua-resty-openssl/lib/resty/openssl.lua         /out/resty/ \
     && cp -a lua-resty-openssl/lib/resty/openssl            /out/resty/openssl \
     && cp -a lua-ffi-zlib/lib/ffi-zlib.lua                   /out/ \
     && cp /usr/local/openresty/lualib/cjson.so /out/
    SAVE ARTIFACT /out AS LOCAL build/lualib

# -----------------------------------------------------------------------------
# Stage 3: runtime image (debian-slim + supervisor + nginx + grafana alloy)
# -----------------------------------------------------------------------------
image:
    ARG IMAGE_NAME=lazycat-monoserver
    ARG IMAGE_TAG=latest
    # Base: official OpenResty image (arm64 + amd64; openresty.org apt repo chỉ có amd64)
    FROM openresty/openresty:bookworm

    # supervisor (quản lý 4 service), curl (healthcheck), alloy (grafana)
    RUN apt-get update \
     && apt-get install -y --no-install-recommends supervisor curl ca-certificates gnupg wget \
     && mkdir -p /etc/apt/keyrings \
     && wget -q -O - https://apt.grafana.com/gpg.key | gpg --dearmor -o /etc/apt/keyrings/grafana.gpg \
     && echo "deb [signed-by=/etc/apt/keyrings/grafana.gpg] https://apt.grafana.com stable main" > /etc/apt/sources.list.d/grafana.list \
     && apt-get update \
     && apt-get install -y --no-install-recommends alloy \
     && rm -rf /var/lib/apt/lists/*

    # binary backend
    COPY +backend/lazycat-api /usr/local/bin/lazycat-api
    RUN chmod +x /usr/local/bin/lazycat-api

    # astro SSR (dist + node_modules + node binary)
    COPY +frontend/dist /app/astro/dist
    COPY +frontend/node_modules /app/astro/node_modules
    COPY +frontend/node /usr/local/bin/node

    # Lua libraries (vendored plain-Lua files from lualib stage)
    COPY +lualib/out/resty /usr/local/openresty/lualib/resty
    COPY +lualib/out/ffi-zlib.lua /usr/local/openresty/lualib/ffi-zlib.lua
    COPY +lualib/out/cjson.so /usr/local/openresty/lualib/cjson.so
    COPY conf/nginx/lua /usr/local/openresty/nginx/lua

    # nginx (OpenResty) — conf/nginx/ now mirrors opsense's split:
    # - http.conf → nginx.conf (http {} shell: log formats, cache path, upstreams, lua runtime)
    # - map.d/*.conf → per-route policy maps
    # - http.d/lazycat.conf → server shell + include vhost/*.conf
    # - http.d/vhost/*.conf → location blocks
    COPY conf/nginx/http.conf /usr/local/openresty/nginx/conf/nginx.conf
    COPY conf/nginx/map/ /usr/local/openresty/nginx/conf/map.d/
    COPY conf/nginx/http.d/ /usr/local/openresty/nginx/conf/http.d/
    RUN mkdir -p /var/cache/nginx /var/run/nginx \
     && chown www-data:www-data /var/cache/nginx

    # Guard: fail build khi config drift (upstream trùng, map thiếu, include chết).
    # nginx -t không cần unix socket/TCP upstream tồn tại.
    RUN /usr/local/openresty/nginx/sbin/nginx -t \
     && /usr/local/openresty/luajit/bin/luajit -e \
        'package.path="/usr/local/openresty/nginx/lua/?.lua;/usr/local/openresty/lualib/?.lua;"..package.path; for _,m in ipairs({"lc.edge","lc.tenant","lc.session","resty.openidc"}) do assert(require(m), m) end' \
     && /usr/local/openresty/luajit/bin/luajit -bl /usr/local/openresty/nginx/lua/lc/edge.lua /dev/null

    # bundle.json canonical cho image (backend exporter ghi vào DATA_DIR;
    # tạm dùng fixture 1E.2 cho tới khi exporter X1.3 có ở Đợt 4).
    # LƯU Ý deploy: /var/lib/lazycat PHẢI là volume, nếu không redeploy image
    # sẽ đè mất bundle runtime (xem docs/06 §7).
    COPY pkgs/backend/crates/models/bundle/tests/fixtures/bundle.json /var/lib/lazycat/bundle.json

    # supervisor + alloy configs (đặt cùng conf/ với nginx)
    COPY conf/supervisord.conf /etc/supervisor/conf.d/lazycat.conf
    COPY conf/alloy/config.alloy /etc/alloy/config.alloy

    # runtime dirs (nginx cache, logs, data)
    RUN mkdir -p /var/log/lazycat \
                 /var/lib/lazycat \
                 /var/log/supervisor

    EXPOSE 80

    # Liveness: block nội bộ 127.0.0.1:8081 → backend /healthz (không phụ thuộc tenant/astro)
    HEALTHCHECK --interval=30s --timeout=5s --retries=3 \
        CMD curl -fsS http://127.0.0.1:8081/healthz || exit 1

    ENTRYPOINT ["/usr/bin/supervisord", "-n", "-c", "/etc/supervisor/supervisord.conf"]

    SAVE IMAGE --push $IMAGE_NAME:$IMAGE_TAG
