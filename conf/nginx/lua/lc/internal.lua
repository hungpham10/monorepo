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
    local ok, err = httpc:connect("unix:/var/run/lazycat.sock")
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

return _M