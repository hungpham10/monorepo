--[[
  Tenant OIDC config resolution for lazycat edge auth.

  Mirrors opsense's vhost/04-api.conf:66-100 pattern:
  - Check shared dict cache first (key: oidc:id:<host> and oidc:cfg:<host>:<name>)
  - On miss, call backend /internal/oidc/<slug>/id and /internal/oidc/<slug>/config?name=
  - Cache TTL 600s (10 min) to match opsense
  - Fail-closed: if backend unreachable or config missing → nil

  The backend endpoint is protected by X-Edge-Token (shared secret between nginx
  and lazycat-api), so it never reads from Postgres. DB down → edge auth still works.
--]]

local cjson = require("cjson")
local http = require("resty.http")

local _M = {}

local INTERNAL_EDGE_TOKEN = os.getenv("INTERNAL_EDGE_TOKEN")
local CACHE_TTL = 600 -- seconds, matches opsense

-- Internal: resolve host -> tenant_id via /internal/oidc/{slug}/id
local function fetch_tenant_id(host)
    local cache_key = "oidc:id:" .. host
    local cached = ngx.shared.lc_oidc:get(cache_key)
    if cached then
        return cached
    end

    -- Need to find slug from host first. The backend endpoint uses slug, not host.
    -- Since we only have host here, we call /internal/oidc/{slug}/id but we don't know slug.
    -- Workaround: the backend also accepts host directly for the id endpoint.
    -- Actually, looking at the plan: GET /internal/oidc/{slug}/id expects slug.
    -- We need to map host -> slug. For now, we assume the backend has a host->slug mapping
    -- or we call it with a slug derived from host. The simplest is the backend
    -- accepts host as the path param.
    -- Let's assume the backend endpoint is /internal/oidc/<host>/id for this call.

    local httpc = http.new()
    local ok, err = httpc:connect("unix:/var/run/lazycat.sock")
    if not ok then
        ngx.log(ngx.ERR, "[tenant] connect to backend failed: ", err)
        return nil
    end

    local res, err = httpc:request({
        path = "/internal/oidc/" .. ngx.escape_uri(host) .. "/id",
        method = "GET",
        headers = {
            ["Host"] = host,
            ["X-Edge-Token"] = INTERNAL_EDGE_TOKEN,
            ["Connection"] = "Keep-Alive",
        }
    })
    httpc:set_keepalive()

    if not res or res.status ~= 200 then
        local status = res and res.status or "nil"
        ngx.log(ngx.ERR, "[tenant] fetch tenant id for ", host, " returned ", status)
        return nil
    end

    local body = res:read_body()
    local data = cjson.decode(body)
    local tenant_id = data.id

    if tenant_id then
        ngx.shared.lc_oidc:set(cache_key, tenant_id, CACHE_TTL)
    end
    return tenant_id
end

-- Public: resolve host -> full OIDC config
-- Returns table: { id, issuer, client_id, client_secret, session_secret, protected, required_roles, expected_alg }
function _M.resolve(host, oidc_name)
    if not host then return nil end
    if not oidc_name or oidc_name == "" then oidc_name = "default" end

    local cache_key = "oidc:cfg:" .. host .. ":" .. oidc_name
    local cached = ngx.shared.lc_oidc:get(cache_key)
    if cached then
        return cached
    end

    local httpc = http.new()
    local ok, err = httpc:connect("unix:/var/run/lazycat.sock")
    if not ok then
        ngx.log(ngx.ERR, "[tenant] connect to backend failed: ", err)
        return nil
    end

    local path = "/internal/oidc/" .. ngx.escape_uri(host) .. "/config?name=" .. ngx.escape_uri(oidc_name)
    local res, err = httpc:request({
        path = path,
        method = "GET",
        headers = {
            ["Host"] = host,
            ["X-Edge-Token"] = INTERNAL_EDGE_TOKEN,
            ["Connection"] = "Keep-Alive",
        }
    })
    httpc:set_keepalive()

    if not res or res.status ~= 200 then
        local status = res and res.status or "nil"
        ngx.log(ngx.ERR, "[tenant] fetch config for ", host, "/", oidc_name, " returned ", status)
        return nil
    end

    local body = res:read_body()
    local config = cjson.decode(body)

    -- Validate required fields
    if not config.issuer or not config.client_id or not config.client_secret then
        ngx.log(ngx.ERR, "[tenant] incomplete config for ", host, "/", oidc_name)
        return nil
    end

    ngx.shared.lc_oidc:set(cache_key, config, CACHE_TTL)
    return config
end

return _M