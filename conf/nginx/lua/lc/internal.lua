--[[
  Internal backend calls for edge auth.

  Mirrors opsense's vhost/04-api.conf:66-100 pattern of calling
  /api/admin/v1/tenant/<host>/auth-config, but targets our new
  /internal/oidc/<host>/{id,config} endpoints on the public socket
  with X-Edge-Token auth.
--]]

local cjson = require("cjson")
local http = require("resty.http")

local _M = {}

local INTERNAL_EDGE_TOKEN = os.getenv("INTERNAL_EDGE_TOKEN")

-- Generic internal call to backend
local function internal_call(host, path)
    local httpc = http.new()
    local ok, err = httpc:connect("unix:/var/run/backend.sock")
    if not ok then
        ngx.log(ngx.ERR, "[internal] connect to backend failed: ", err)
        return nil, "backend_unavailable"
    end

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
        ngx.log(ngx.ERR, "[internal] ", path, " for ", host, " returned ", status)
        return nil, "backend_error"
    end

    local body = res:read_body()
    return cjson.decode(body), nil
end

-- GET /internal/oidc/<host>/id
function _M.get_tenant_id(host)
    return internal_call(host, "/internal/oidc/" .. ngx.escape_uri(host) .. "/id")
end

-- GET /internal/oidc/<host>/config?name=
function _M.get_tenant_config(host, oidc_name)
    if not oidc_name or oidc_name == "" then oidc_name = "default" end
    local path = "/internal/oidc/" .. ngx.escape_uri(host) .. "/config?name=" .. ngx.escape_uri(oidc_name)
    return internal_call(host, path)
end

-- GraphQL edge gate: allow only remote_addr inside INTERNAL_GRAPHQL_ALLOW_CIDRS.
--
-- TODO: implement real CIDR matching (or vendor resty.iputils). Until then this
-- matches an entry only when it is the exact address or an exact-host /32 or
-- /128 (e.g. "127.0.0.1", "127.0.0.1/32", "::1/128"); broader ranges such as
-- "10.0.0.0/8" do not match yet.
local function ip_allowed(remote, allowlist)
    if not remote or not allowlist or allowlist == "" then
        return false
    end
    for entry in allowlist:gmatch("[^,%s]+") do
        -- TODO: replace with CIDR matching. Current behaviour only matches when
        -- the address equals the entry (a /32 or /128 also reduces to this).
        local base = entry:match("^([^/]+)")
        if base == remote then
            return true
        end
    end
    return false
end

-- Called from access_by_lua_block for /api/<slug>/v<N>/graphql.
-- Non-allowlisted callers get 404 (not 403) so the endpoint stays hidden.
function _M.graphql_gate()
    local allowlist = os.getenv("INTERNAL_GRAPHQL_ALLOW_CIDRS")
    local remote = ngx.var.remote_addr
    if not ip_allowed(remote, allowlist) then
        ngx.log(ngx.WARN, "[graphql] denied remote_addr=", remote or "nil")
        ngx.exit(404)
    end
end

return _M