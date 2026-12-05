--[[
  Per-tenant session options for lua-resty-session.

  Mirrors opsense's vhost/02-openid.conf:88-107, but centralized so
  login/callback/logout cannot drift apart (opsense repeats the whole table
  three times and its own comment warns about "session mismatch").

  Storage = "shm" with zone = "sessions" (created in http.conf).
  Audience = "lazycat:" .. slug — isolates sessions per tenant.
  Secret = tenant's session_secret (from config, env-backed).
--]]

local _M = {}

-- Build session_opts for a given tenant config
-- config = table from tenant.resolve()
function _M.build_session_opts(config)
    local session_opts = {
        -- Cookie-based sessions would work too, but shm is simpler for single-container
        -- and avoids the cookie size limit. Redis is for multi-replica (later phase).
        storage = "shm",
        shm = {
            zone = "sessions",     -- matches lua_shared_dict sessions in http.conf
            prefix = "lc:",        -- namespace to avoid collisions
        },

        -- Isolation: each tenant gets its own audience + secret
        audience = "lazycat:" .. (config.id or "unknown"),
        secret = config.session_secret or os.getenv("OIDC_SESSION_SECRET"),

        -- Cookie hardening (browser is always HTTPS via Cloudflare)
        cookie_http_only = true,
        cookie_secure = true,
        cookie_same_site = "Lax",

        -- Session lifetime tuned for a staff tool
        remember = true,
        idling_timeout = 1800,      -- 30 min idle
        rolling_timeout = 28800,    -- 8 hours rolling
        absolute_timeout = 86400,   -- 24 hours absolute
    }

    return session_opts
end

-- Build openidc authenticate opts for a given tenant config
function _M.build_openidc_opts(config, host, oidc_name)
    local redirect_uri = "https://" .. host .. "/callback?oidc_name=" .. oidc_name

    local opts = {
        discovery = config.issuer .. "/.well-known/openid-configuration",
        client_id = config.client_id,
        client_secret = config.client_secret,
        redirect_uri = redirect_uri,
        scope = "openid email profile offline_access",
        token_signing_alg_values_expected = { config.expected_alg or "RS256" },
        ssl_verify = "yes",
        accept_none_alg = false,
        accept_unsupported_alg = false,
        refresh_session_interval = 300,
        cache_segment = "oidc_" .. (config.id or "0"),
        session_contents = { id_token = true, user = true, access_token = true, refresh_token = true },
    }

    return opts
end

return _M