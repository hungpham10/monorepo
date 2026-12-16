VERSION 0.8

# =============================================================================
# Lazy Cat Petverse — monoserver image (nginx + backend + astro + alloy)
# Build:  earthly +image
# Push:   earthly +image --push --IMAGE_NAME=ghcr.io/<owner>/lazycat-monoserver
#
# Mirrors opsense-rs/Earthfile:serve pattern - single fat OpenResty image with
# lua-resty modules cloned directly. No separate lualib stage, no cjson build.
# =============================================================================

# -----------------------------------------------------------------------------
# Stage 1: build backend Rust (release)
# -----------------------------------------------------------------------------
backend:
    FROM rust:1-slim-bookworm
    WORKDIR /build
    COPY pkgs/backend/Cargo.toml pkgs/backend/Cargo.lock ./
    COPY pkgs/backend/crates ./crates
    RUN cargo build --release --locked -p cmds
    SAVE ARTIFACT target/release/backend AS LOCAL build/backend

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
# -----------------------------------------------------------------------------
image:
    ARG IMAGE_NAME=lazycat-monoserver
    ARG IMAGE_TAG=latest
    # Fat base: prebuilt cjson.so + lua-resty core modules; arm64+amd64.
    FROM openresty/openresty:1.27.1.2-4-bookworm-fat

    # Runtime deps: supervisor (quản lý 4 service), curl (healthcheck), alloy (grafana), git (for cloning lua-resty modules)
    RUN apt-get update && \
        DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
            supervisor curl ca-certificates gnupg wget git && \
        mkdir -p /etc/apt/keyrings && \
        wget -q -O - https://apt.grafana.com/gpg.key | gpg --dearmor -o /etc/apt/keyrings/grafana.gpg && \
        echo "deb [signed-by=/etc/apt/keyrings/grafana.gpg] https://apt.grafana.com stable main" > /etc/apt/sources.list.d/grafana.list && \
        apt-get update && apt-get install -y --no-install-recommends alloy && \
        apt-get clean && rm -rf /var/lib/apt/lists/*

    # Lua-resty modules — clone directly into fat image's lualib (opsense pattern)
    RUN cd /tmp && \
        git clone --depth 1 https://github.com/zmartzone/lua-resty-openidc.git && \
        cp -av lua-resty-openidc/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-openidc && \
        git clone --depth 1 https://github.com/fffonion/lua-resty-openssl.git && \
        cp -av lua-resty-openssl/lib/resty/* /usr/local/openresty/lualib/resty/ && \
        rm -rf lua-resty-openssl && \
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
        rm -rf lua-ffi-zlib

    # binary backend
    COPY +backend/backend /usr/local/bin/backend
    RUN chmod +x /usr/local/bin/backend

    # astro SSR (dist + node_modules + node binary)
    COPY +frontend/dist /app/astro/dist
    COPY +frontend/node_modules /app/astro/node_modules
    COPY +frontend/node /usr/local/bin/node

    # nginx configs — mirrors opsense structure:
    # - http.conf → nginx.conf
    # - map/ → map.d/
    # - http.d/ → http.d/ (includes www.conf + vhost/*.conf)
    COPY conf/nginx/http.conf /usr/local/openresty/nginx/conf/nginx.conf
    COPY conf/nginx/map/ /usr/local/openresty/nginx/conf/map.d/
    COPY conf/nginx/http.d/ /usr/local/openresty/nginx/conf/http.d/
    RUN mkdir -p /var/cache/nginx /var/run/nginx \
     && chown www-data:www-data /var/cache/nginx

    # Verify: nginx config is valid and lua modules load
    RUN /usr/local/openresty/nginx/sbin/nginx -t

    # bundle.json canonical cho image (backend exporter ghi vào DATA_DIR;
    # tạm dùng fixture cho tới khi exporter có ở Đợt 4).
    # LƯU Ý deploy: /var/lib/lazycat PHẢI là volume, nếu không redeploy image
    # sẽ đè mất bundle runtime (xem docs/06 §7).
    COPY pkgs/backend/crates/models/bundle/tests/fixtures/bundle.json /var/lib/lazycat/bundle.json

    # supervisor + alloy configs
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

    SAVE IMAGE $IMAGE_NAME:$IMAGE_TAG
