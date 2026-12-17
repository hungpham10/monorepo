# Nginx Configuration Guide for Lazy Cat Petverse

## Overview

This directory contains the nginx/OpenResty configuration for the Lazy Cat Petverse monoserver. The configuration follows the opsense-rs pattern with a split structure for maintainability.

## Directory Structure

```
conf/nginx/
├── http.conf          # Main http {} block (upstreams, lua settings, maps, includes)
├── www.conf           # Server blocks (public :80, incl. health/metrics/status)
├── map/
│   ├── 01-jwt.conf    # Auth routing maps ($jwt_required, $oidc_name)
│   ├── 02-widgets.conf
│   ├── 03-docs.conf
│   ├── 04-attack.conf
│   └── 05-cors.conf   # CORS origin map
├── vhost/
│   ├── 01-system.conf     # /health, /metrics endpoints
│   ├── 02-openid.conf     # /login, /logout, /callback (OIDC)
│   ├── 03-openbb.conf     # OpenBB/docs endpoints
│   ├── 04-api.conf        # Main API auth + routing (lua-resty-openidc + JWKS)
│   └── 05-docs.conf       # Swagger/OpenAPI docs
├── lua/              # (Removed - not used in this version)
└── AGENTS.md         # This file
```

## Key Configuration Files

### http.conf
- **Upstreams**: `backend` (unix:/var/run/backend.sock), `astro_ssr` (127.0.0.1:4321)
- **Lua runtime**: `lua_package_path`, `lua_package_cpath` pointing to `/usr/local/openresty/lualib/`
- **Shared dicts**: `discovery`, `jwks`, `sessions`, `lc_oidc`
- **Rate limit zones**: `feedback`, `search`, `ingest`
- **Resolver**: 1.1.1.1, 8.8.8.8 (for cosocket DNS)
- **Includes**: `map.d/*.conf`, `http.d/*.conf`

### www.conf
Two server blocks:
1. **Public** (port 80): Cloudflare → nginx → Astro SSR + backend
2. **Same :80** (no separate listener): `/healthz`, `/metrics`, `/nginx_status`

### map/01-jwt.conf
Auth flow mapping using nginx `map` directives:
- `$jwt_required`: 0=public, 1=force JWT, 2=require auth (401)
- `$oidc_name`: Auth config selector (default="default")

**Key routes:**
- Public GET: `/api/<slug>/v1/health`, `/search`, `/products`, `/categories`
- Public POST: `/api/<slug>/v1/feedback`, `/ingest/`
- OAuth2 device flow: `/api/oauth/v1/device/*`
- Webhooks: `/api/webhook/`
- Staff UI (302 to IdP): `/staff/`, `/login`, `/logout`, `/callback`
- Staff API (401 JSON): `/api/staff/`, `/api/admin/`

### map/05-cors.conf
CORS origin allowlist:
```nginx
map $http_origin $cors_origin {
    default "";
    "~^https?://localhost(:\d+)?$" $http_origin;
    "~^https?://127\.0\.0\.1(:\d+)?$" $http_origin;
}
```

### vhost/04-api.conf
Main API auth handler (inline Lua):
- CORS OPTIONS handling
- Public path bypass (jwt_required=0)
- Bearer token verification (JWKS or HS256)
- Base token (abt_*) introspection via admin API
- OIDC fallback (cookie/session) for web
- Sets headers: `X-Tenant-Id`, `X-User-Id`, `X-User-Role`, `X-Client-Id`, `X-Audience-Id`

### vhost/02-openid.conf
OIDC endpoints:
- `/login` — initiates OIDC flow
- `/logout` — destroys session, redirects to IdP logout
- `/callback` — completes OIDC flow, sets session cookie

All fetch tenant auth config dynamically from backend `/api/admin/v1/tenant/<host>/auth-config?name=<oidc_name>`

## How to Add New Routes

### 1. Public API endpoint
Add to `map/01-jwt.conf` in section A:
```nginx
~ ^GET/api/[a-z0-9-]+/v[0-9]+/your-endpoint$    0;
```

### 2. Authenticated API endpoint
Routes default to `jwt_required=2` (require auth). No map entry needed unless you want different behavior.

### 3. Staff UI page (302 to IdP)
```nginx
~ ^/your-page$    1;
```

### 4. New OIDC provider
1. Add provider config to backend (tenant auth-config)
2. Add mapping in `map/01-jwt.conf` section B:
```nginx
~ ^/your-path/    "your-provider-name";
```

### 5. CORS for new origin
Add to `map/05-cors.conf`:
```nginx
"~^https?://your-domain\.com$" $http_origin;
```

## Lua Modules (cloned at build time)

The following lua-resty modules are cloned into `/usr/local/openresty/lualib/resty/` during image build:
- `lua-resty-openidc` — OIDC authentication
- `lua-resty-openssl` — OpenSSL bindings
- `lua-resty-jwt` — JWT verification
- `lua-resty-session` — Session management (SHM/Redis)
- `lua-resty-http` — HTTP client for cosocket calls
- `lua-ffi-zlib` — zlib compression
- `lua-resty-redis` — Redis client

## Building the Image

```bash
# Using Earthly (preferred)
earthly +image --push --IMAGE_NAME=ghcr.io/hungpham10/lazycat-monoserver --IMAGE_TAG=vX.Y.Z

# Using Docker (multi-platform)
docker buildx build --platform linux/amd64,linux/arm64 \
  -t ghcr.io/hungpham10/lazycat-monoserver:vX.Y.Z --push .
```

## Testing Locally

```bash
# Start services
docker-compose up -d

# Test endpoints
curl http://localhost/api/petverse/v1/health
curl http://localhost/api/petverse/v1/search?q=test
curl http://127.0.0.1:80/healthz
curl http://localhost/login
```

## Important Notes

1. **No `lua/` directory** — This version uses inline Lua in vhost files (opsense pattern), not separate Lua modules.

2. **Dynamic tenant config** — All OIDC settings fetched from backend at runtime via `/api/admin/v1/tenant/<host>/auth-config?name=<oidc_name>`. No hardcoded secrets in nginx.

3. **Socket paths** — Backend listens on `/var/run/backend.sock` (defined in `http.conf` upstream).

4. **Rate limiting** — Zones defined in `http.conf`, applied in `vhost/01-public.conf` (moved to opsense's `04-api.conf`).

5. **CORS** — Handled in `vhost/04-api.conf` OPTIONS block using `$cors_origin` from `map/05-cors.conf`.

6. **Healthchecks** — All on `:80` (`/healthz`); `/metrics` and `/nginx_status` stay loopback-only inside the block.

## Troubleshooting

| Issue | Check |
|-------|-------|
| 404 on `/login` | Verify `vhost/02-openid.conf` exists in image |
| 401 on public API | Check `map/01-jwt.conf` regex matches your path |
| CORS errors | Verify origin in `map/05-cors.conf` |
| Lua module not found | Check `lua_package_path`/`cpath` in `http.conf` |
| Auth config not loading | Check backend `/api/admin/v1/tenant/<host>/auth-config` endpoint |

## References

- opsense-rs nginx config: `../opsense-rs/conf/nginx/`
- Architecture docs: `../../docs/architecture.md`, `../../docs/04-nginx-and-oidc.md`
- Backend API routes: `../../pkgs/backend/crates/cmds/src/api/v1.rs`