-- Petverse admin OIDC wiring (idempotent).
--
-- Production tenant 1 (findaily.vn) has the Auth0 browser app in `sys_oidc`
-- named `openapi`; tenant 2 (lazycatpetverse.dpdns.org) had no OIDC row and
-- the backend admin verifier looks for `admin`. Reuse the same existing Auth0
-- provider under the names the edge/backend expect:
--   * tenant 1: `default` (browser login), `admin` (admin API verifier)
--   * tenant 2: `default`, `admin`
-- Tenant-2 secret references need their own sys_token_map rows because secret
-- decryption verifies tenant ownership. We copy the sealed blobs; the existing
-- decrypt_optional path accepts the legacy empty-AAD layout used by the seed.
-- No external redirect URI change is needed: the edge brokers tenant-2 logins
-- through the already-registered findaily /callback URL.

-- Identity sequences may lag behind manually seeded ids; advance them before
-- inserting new rows.
SELECT setval(pg_get_serial_sequence('sys_token_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_token_map));
SELECT setval(pg_get_serial_sequence('sys_oidc', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_oidc));

DO $$
DECLARE
  v_client_secret BIGINT;
  v_session_secret BIGINT;
BEGIN
  -- Tenant-2 copies of the Auth0 client/session secrets (if openapi exists).
  INSERT INTO sys_token_map (tenant_id, service, token)
  SELECT 2, 'petverse_admin_oidc_client_secret', m.token
  FROM sys_oidc o
  JOIN sys_token_map m ON m.id = o.oidc_client_secret
  WHERE o.tenant_id = 1 AND o.name = 'openapi'
  ON CONFLICT (tenant_id, service) DO NOTHING;

  INSERT INTO sys_token_map (tenant_id, service, token)
  SELECT 2, 'petverse_admin_session_secret', m.token
  FROM sys_oidc o
  JOIN sys_token_map m ON m.id = o.session_secret
  WHERE o.tenant_id = 1 AND o.name = 'openapi'
  ON CONFLICT (tenant_id, service) DO NOTHING;

  SELECT id INTO v_client_secret FROM sys_token_map
    WHERE tenant_id = 2 AND service = 'petverse_admin_oidc_client_secret';
  SELECT id INTO v_session_secret FROM sys_token_map
    WHERE tenant_id = 2 AND service = 'petverse_admin_session_secret';

  -- Tenant 1 default/admin aliases of openapi.
  INSERT INTO sys_oidc (tenant_id, name, jwt_mode, oidc_issuer, oidc_jwks_url,
                        oidc_client_id, oidc_client_secret, oidc_expected_alg, session_secret)
  SELECT 1, alias.name, o.jwt_mode, o.oidc_issuer, o.oidc_jwks_url,
         o.oidc_client_id, o.oidc_client_secret, o.oidc_expected_alg, o.session_secret
  FROM sys_oidc o
  CROSS JOIN (VALUES ('default'), ('admin')) AS alias(name)
  WHERE o.tenant_id = 1 AND o.name = 'openapi'
  ON CONFLICT (tenant_id, name) DO NOTHING;

  -- Tenant 2 default/admin rows pointing at the same Auth0 app.
  INSERT INTO sys_oidc (tenant_id, name, jwt_mode, oidc_issuer, oidc_jwks_url,
                        oidc_client_id, oidc_client_secret, oidc_expected_alg, session_secret)
  SELECT 2, alias.name, o.jwt_mode, o.oidc_issuer, o.oidc_jwks_url,
         o.oidc_client_id, COALESCE(v_client_secret, o.oidc_client_secret),
         o.oidc_expected_alg, COALESCE(v_session_secret, o.session_secret)
  FROM sys_oidc o
  CROSS JOIN (VALUES ('default'), ('admin')) AS alias(name)
  WHERE o.tenant_id = 1 AND o.name = 'openapi'
  ON CONFLICT (tenant_id, name) DO NOTHING;
END $$;

SELECT setval(pg_get_serial_sequence('sys_oidc', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_oidc));
SELECT setval(pg_get_serial_sequence('sys_token_map', 'id'),
              (SELECT COALESCE(MAX(id), 1) FROM sys_token_map));
