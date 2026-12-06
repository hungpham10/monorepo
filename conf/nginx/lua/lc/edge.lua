--[[
  Edge auth entry points for protected locations.

  Called from vhost/*.conf access_by_lua_block:
    - edge.require_user()      -> UI: 302 to IdP, 403 if role missing, 503 fail-closed
    - edge.require_user_api()  -> API: 401 JSON instead of a redirect
    - edge.login()             -> /login  (starts auth flow)
    - edge.logout()            -> /logout (destroys session, redirects to IdP logout)
    - edge.callback()          -> /callback (completes auth flow, sets cookie)

  All functions read ngx.var.lc_scope (0=public, 1=UI, 2=API) and
  ngx.var.lc_oidc_name from map/01-auth.conf, so the same Lua can protect
  any location added to the map.
--]]

local openidc = require("resty.openidc")
local tenant = require("lc.tenant")
local session = require("lc.session")

local _M = {}

-- Common: resolve tenant config and build openidc/session options
local function prepare_auth()
    local host = ngx.var.host
    if not host then
        ngx.log(ngx.ERR, "[edge] no Host header")
        return nil, "no_host"
    end

    local oidc_name = ngx.var.lc_oidc_name or "default"
    local config = tenant.resolve(host, oidc_name)
    if not config then
        ngx.log(ngx.ERR, "[edge] no OIDC config for ", host, "/", oidc_name)
        return nil, "no_config"
    end

    local opts = session.build_openidc_opts(config, host, oidc_name)
    local session_opts = session.build_session_opts(config)

    return config, opts, session_opts
end

-- Publish identity through nginx variables (set in server block, read by locations).
-- Roles come from the user's actual claim (required_claim, default "roles"),
-- never from config.required_roles (that is the allowlist, not the user's roles).
local function user_roles_from_claim(id_token, config)
    local raw = id_token[config.required_claim or "roles"]
    if not raw then return "" end
    if type(raw) == "string" then return raw end
    if type(raw) == "table" then return table.concat(raw, ",") end
    return ""
end

local function publish_identity(id_token, user, config)
    ngx.var.lc_user_id = id_token.sub or ""
    ngx.var.lc_user_email = user and user.email or ""
    ngx.var.lc_user_roles = user_roles_from_claim(id_token, config)
    ngx.var.lc_tenant_slug = config.id and tostring(config.id) or ""
end

-- UI: 302 to IdP, 403 if role missing, 503 fail-closed
function _M.require_user()
    local scope = ngx.var.lc_scope
    if scope == "0" or scope == 0 then
        return -- public, nothing to do
    end

    local config, opts, session_opts = prepare_auth()
    if not config then
        ngx.status = 503
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "OIDC configuration unavailable" }))
        ngx.exit(503)
    end

    local res, err = openidc.authenticate(opts, nil, nil, session_opts)
    if err then
        ngx.log(ngx.ERR, "[edge] OIDC authenticate failed: ", err)
        if scope == "1" then
            ngx.status = 503
            ngx.header["Content-Type"] = "application/json"
            ngx.say(cjson.encode({ error = "Authentication service unavailable" }))
            ngx.exit(503)
        end
        return
    end

    if not res.id_token then
        if scope == "1" then
            ngx.status = 302 -- openidc handles redirect
            return
        end
        ngx.status = 401
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "Missing Authorization" }))
        ngx.exit(401)
    end

    -- Role gate: if required_roles is set, user must have at least one
    if config.required_roles and #config.required_roles > 0 then
        local user_roles = res.id_token[config.required_claim or "roles"]
        if not user_roles then user_roles = {} end
        if type(user_roles) == "string" then user_roles = { user_roles } end

        local has_role = false
        for _, req_role in ipairs(config.required_roles) do
            for _, user_role in ipairs(user_roles) do
                if user_role == req_role then
                    has_role = true
                    break
                end
            end
            if has_role then break end
        end

        if not has_role then
            ngx.status = 403
            ngx.header["Content-Type"] = "application/json"
            ngx.say(cjson.encode({ error = "Insufficient role", required = config.required_roles }))
            ngx.exit(403)
        end
    end

    publish_identity(res.id_token, res.user, config)
end

-- API: 401 JSON instead of a redirect
function _M.require_user_api()
    local scope = ngx.var.lc_scope
    if scope == "0" or scope == 0 then
        return
    end

    local config, opts, session_opts = prepare_auth()
    if not config then
        ngx.status = 503
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "OIDC configuration unavailable" }))
        ngx.exit(503)
    end

    -- For API, we use bearer_only = true so it doesn't redirect
    opts.bearer_only = true

    local res, err = openidc.authenticate(opts, nil, nil, session_opts)
    if err then
        ngx.log(ngx.ERR, "[edge] OIDC API authenticate failed: ", err)
        ngx.status = 503
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "Authentication service unavailable" }))
        ngx.exit(503)
    end

    if not res.id_token then
        ngx.status = 401
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "Missing Authorization" }))
        ngx.exit(401)
    end

    -- Role gate (same as UI)
    if config.required_roles and #config.required_roles > 0 then
        local user_roles = res.id_token[config.required_claim or "roles"]
        if not user_roles then user_roles = {} end
        if type(user_roles) == "string" then user_roles = { user_roles } end

        local has_role = false
        for _, req_role in ipairs(config.required_roles) do
            for _, user_role in ipairs(user_roles) do
                if user_role == req_role then
                    has_role = true
                    break
                end
            end
            if has_role then break end
        end

        if not has_role then
            ngx.status = 403
            ngx.header["Content-Type"] = "application/json"
            ngx.say(cjson.encode({ error = "Insufficient role", required = config.required_roles }))
            ngx.exit(403)
        end
    end

    publish_identity(res.id_token, res.user, config)
end

-- /login: start the OIDC flow
function _M.login()
    local config, opts, session_opts = prepare_auth()
    if not config then
        ngx.status = 503
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "OIDC configuration unavailable" }))
        ngx.exit(503)
    end

    local res, err = openidc.authenticate(opts, nil, nil, session_opts)
    if err then
        ngx.log(ngx.ERR, "[edge] login failed: ", err)
        ngx.status = 503
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "Login initiation failed" }))
        ngx.exit(503)
    end

    -- openidc handles the redirect
    if res and res.id_token then
        publish_identity(res.id_token, res.user, config)
        ngx.redirect("/")
    end
end

-- /logout: destroy session and redirect to IdP logout
function _M.logout()
    local config, opts, session_opts = prepare_auth()
    if not config then
        ngx.redirect("/")
        return
    end

    -- openidc logout: destroys session, calls IdP end_session_endpoint if available
    local res, err = openidc.logout(opts, session_opts)
    if err then
        ngx.log(ngx.ERR, "[edge] logout failed: ", err)
    end

    -- openidc.logout handles redirect to IdP or home
    if res then
        return
    end

    ngx.redirect("/")
end

-- /callback: complete OIDC flow, set cookie
function _M.callback()
    local config, opts, session_opts = prepare_auth()
    if not config then
        ngx.status = 500
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "OIDC configuration unavailable" }))
        ngx.exit(500)
    end

    local res, err, target = openidc.authenticate(opts, nil, nil, session_opts)
    if err then
        ngx.log(ngx.ERR, "[edge] callback failed: ", err)
        ngx.status = 500
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "Callback authentication failed: " .. err }))
        ngx.exit(500)
    end

    if not res.id_token then
        ngx.status = 401
        ngx.header["Content-Type"] = "application/json"
        ngx.say(cjson.encode({ error = "Authentication failed" }))
        ngx.exit(401)
    end

    publish_identity(res.id_token, res.user, config)

    -- Redirect to target (original requested URL) or home
    ngx.redirect(target or "/")
end

return _M