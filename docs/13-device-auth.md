# Device key authentication

## 1. Purpose

Automated clients (for example the findaily price-ingest job calling
`POST /api/<slug>/v2/investing/stores/{store}/products/{product}/price`) authenticate with a
per-device key pair instead of OAuth2. Each device generates its own keys locally, enrolls once
with an admin approval, signs every request, and rotates its keys before they expire.

The server never holds a device's private key: it stores only the device's public keys plus its
own per-version key pairs, sealed with `MASTER_KEY`.

## 2. Keys

| Side | Signing key | Encryption key |
|---|---|---|
| Device | Ed25519 (identity + request signature) | X25519 (ECDH) |
| Server (per key version) | Ed25519 (certificate + response signature) | X25519 (ECDH) |

- Client private keys stay on the device: credential file mode `0600`, default
  `~/.config/lazycat/device.json`, override with `LAZYCAT_DEVICE_FILE`.
- Server private keys are sealed by `crypto::seal` with `MASTER_KEY`, AAD
  `device:{device_id}:{version}` (pairing keys use `device-pair:{pair_id}`).
- Envelope encryption uses X25519 ECDH + HKDF-SHA256 (`salt = device_id` or `pair_id`,
  `info = lazycat-device-envelope-v1`) and AES-256-GCM with `nonce(12) || ct+tag`. Both sides
  derive the same key from their own private key and the peer's public key.

## 3. Enrollment (pairing)

1. `POST /api/oauth/v1/device/pair` (edge public, backend verifies the proof)
   ```json
   {
     "device_name": "findaily-price",
     "client_sign_pub": "<b64url-no-pad 32 bytes>",
     "client_enc_pub": "<b64url-no-pad 32 bytes>",
     "proof": "<base64url Ed25519 signature>"
   }
   ```
   `proof` signs `pair-v1|{device_name}|{client_sign_pub}|{client_enc_pub}` (the base64url
   strings exactly as sent). The response is
   `{pair_id, user_code, verification_uri, expires_in, interval, server_sign_pub,
   server_enc_pub, device_code}`. `device_code` is returned once; the DB stores only its SHA-256.

2. An admin approves on the admin socket (OIDC + RBAC, permission `device:write`):
   ```http
   POST /api/admin/v1/devices/pair/approve
   {
     "user_code": "ABCD2345",
     "tenant_id": 1,
     "scopes": ["price:write"],
     "ttl_secs": 2592000,
     "refresh_before_secs": 604800,
     "overlap_secs": 86400
   }
   ```
   The three duration fields are optional per-device overrides (see §7). Response:
   `{approved: true, pair_id, tenant_id, scopes}`.

3. `POST /api/oauth/v1/device/pair/token` with `{pair_id, device_code}` polls the pair.
   `202 {status: "pending"}` while waiting, `410 {error: "expired"}` when the pair expired, and
   on approval `200 {status: "approved", device_id, envelope}`. Polling consumes the pair once,
   in the same transaction that creates the device and its key version 1.

4. The device decrypts `envelope` with ECDH using `pair_id` as HKDF salt and AAD
   `enroll|{pair_id}`. The plaintext is `{certificate, server_signature}`:
   ```json
   {
     "certificate": {
       "v": 1,
       "device_id": "...",
       "tenant_id": 1,
       "version": 1,
       "client_sign_pub": "...",
       "client_enc_pub": "...",
       "server_sign_pub": "...",
       "server_enc_pub": "...",
       "scopes": ["price:write"],
       "not_before": "2027-01-01T00:00:00Z",
       "refresh_at": "2027-01-24T00:00:00Z",
       "expires_at": "2027-01-31T00:00:00Z"
     },
     "server_signature": "<base64url>"
   }
   ```
   `server_signature` is Ed25519 over `cert-v1\n` followed by the compact JSON serialization of
   `certificate` (fields in the order above, timestamps as RFC 3339). The device verifies it
   with `server_sign_pub`, then stores the credential.

`DEVICE_VERIFICATION_URI` sets the `verification_uri` string returned by `/pair` (default
`/api/oauth/v1/device/pair`).

## 4. Signed requests

Every authenticated call carries these headers:

| Header | Value |
|---|---|
| `X-Device-Id` | Device id from the certificate |
| `X-Device-Key-Version` | Key version in use |
| `X-Timestamp` | Unix seconds; must be within `DEVICE_CLOCK_SKEW_SECS` (default 300) of server time |
| `X-Nonce` | Random string, 8–128 chars, unique per device |
| `X-Signature` | Base64url-no-pad Ed25519 signature over the canonical string |

Canonical string (`sha256` is lowercase hex; `path_and_query` is the request path plus query
exactly as sent, e.g. `/api/findaily/v2/investing/.../price?x=1`):

```text
v1
{METHOD}
{path_and_query}
{sha256(body)}
{timestamp}
{nonce}
{device_id}
{key_version}
```

Verification order on the server, fail-closed:

1. Parse headers and check timestamp skew.
2. Load the device (must be `active`) and key version (must be `active`, `not_before` reached,
   and not past `expires_at` / `overlap_until`; see §7).
3. Verify the Ed25519 signature with `client_sign_pub`.
4. Record the nonce in `sys_device_nonce` (expires after `DEVICE_NONCE_WINDOW_SECS`, default
   300 s) and reject repeats as replay. The nonce is only recorded after a valid signature, and
   the Postgres-backed table makes replay rejection work across processes/replicas and restarts.
5. Touch `last_used_at` and retire expired overlap keys.

Route guards then check the device's tenant against the route tenant and the required scope.

Responses from guarded routes are signed by the server's key version for that device:

| Header | Value |
|---|---|
| `X-Server-Timestamp` | Unix seconds |
| `X-Server-Nonce` | Random response nonce |
| `X-Server-Signature` | Base64url Ed25519 over the canonical response string |

```text
v1-response
{status}
{sha256(body)}
{server_timestamp}
{server_nonce}
{request_nonce}
```

`request_nonce` is the `X-Nonce` of the request being answered. Clients verify with the
`server_sign_pub` from the current key version. When the headers are present, an invalid or
missing verification is an error; the Rust client fails closed.

## 5. Endpoints

| Method & path | Listener | Auth | Handler |
|---|---|---|---|
| `POST /api/oauth/v1/device/pair` | public | proof of possession | start pairing |
| `POST /api/oauth/v1/device/pair/token` | public | pair id + device code | poll / consume pairing |
| `POST /api/oauth/v1/device/rotate` | public | device signature (current key) | issue key version + 1 |
| `GET /api/admin/v1/devices[?tenant_id=<id>]` | admin socket | `device:read` | `{devices: [...]}` |
| `POST /api/admin/v1/devices/pair/approve` | admin socket | `device:write` | approve a `user_code` |
| `DELETE /api/admin/v1/devices/{id}` | admin socket | `device:write` | revoke device and all keys |
| `PATCH /api/admin/v1/devices/{id}` | admin socket | `device:write` | update duration overrides |

The three device endpoints are marked public in `conf/nginx/map/01-jwt.conf` (`0`), before the
generic `/api/oauth/` protection rule. Nginx keeps `POST /api/<slug>/v2/investing/*` public at
the edge; the backend enforces the device signature there.

### Guarded routes

`POST /api/<slug>/v2/investing/stores/{store}/products/{product}/price` calls the device guard
with scope `price:write`, checks the device tenant equals the route tenant, and signs the
response. `DEVICE_AUTH_ENFORCE` controls rollout:

| `DEVICE_AUTH_ENFORCE` | No device headers | Device headers present |
|---|---|---|
| `true` (default) | `401 missing device signature` | verified, tenant + scope enforced |
| `false` | legacy behavior (accepted) | verified, tenant + scope enforced |

Status mapping: malformed headers `400`; invalid signature / stale timestamp / replay / expired
key / revoked device `401`; tenant mismatch or missing scope `403`; verification unavailable
`503`.

## 6. Rotation, overlap, revocation

`POST /api/oauth/v1/device/rotate` is signed with the current key and body
`{new_client_sign_pub, new_client_enc_pub}` generated fresh on the device. In one transaction
the server sets the current key's `overlap_until = now + overlap_secs`, inserts key version
`current + 1` (`active`, `not_before = now`), and updates the device's
`current_key_version` / `refresh_at` / `expires_at`. The response carries the new
`server_sign_pub` / `server_enc_pub` plus an `envelope` encrypted to the **new** client
encryption key (HKDF salt `device_id`, AAD `rotate|{device_id}|{version}`), containing a new
signed certificate. The device verifies the response signature (old server key), decrypts the
envelope, verifies the new certificate, writes the credential atomically, and only then uses
the new key.

Inside the overlap window the previous key version still verifies requests, so in-flight jobs
do not fail. Lazy sweeping marks expired keys `retired` after `overlap_until`.

- **Expired device:** requests are rejected with `401 device key expired`. With
  `DEVICE_EXPIRED_GRACE_SECS > 0` the device may still rotate during a short grace window;
  after that it must re-enroll.
- **Revocation:** `DELETE /api/admin/v1/devices/{id}` sets the device and all its keys to
  `revoked`; the next request is rejected immediately (verification reads the database, no
  auth cache).

## 7. Configurable durations

Global defaults are read from env at startup (`DeviceConfig::from_env`):

| Env var | Default | Meaning |
|---|---|---|
| `DEVICE_TTL_SECS` | `2592000` (30 d) | Key version lifetime from issue/rotate |
| `DEVICE_REFRESH_BEFORE_SECS` | `604800` (7 d) | Rotate this long before `expires_at`; clamped, never after `expires_at` |
| `DEVICE_OVERLAP_SECS` | `86400` (24 h) | Old key stays valid after rotation |
| `DEVICE_EXPIRED_GRACE_SECS` | `0` (off) | Allow rotation (not normal requests) this long after expiry |
| `DEVICE_MAX_TTL_SECS` | `15552000` (180 d) | Upper bound for any per-device TTL |
| `DEVICE_PAIR_TTL_SECS` | `600` | Pairing code lifetime |
| `DEVICE_NONCE_WINDOW_SECS` | `300` | Replay window for request nonces |
| `DEVICE_CLOCK_SKEW_SECS` | `300` | Accepted timestamp skew |
| `DEVICE_AUTH_ENFORCE` | `true` | Require device signature on guarded routes; only an explicit `0/false/no/off` disables it |
| `DEVICE_VERIFICATION_URI` | `/api/oauth/v1/device/pair` | Returned in pair start |

Per-device overrides live in `sys_device` (`ttl_secs`, `refresh_before_secs`, `overlap_secs`),
set at approval or with `PATCH /api/admin/v1/devices/{id}`. Empty fields fall back to the
global default. `ttl_secs` must be within `1..=DEVICE_MAX_TTL_SECS` (`400` otherwise);
`refresh_before_secs` and `overlap_secs` must be `>= 0`.

Derived times handed to the client in the certificate:

- `expires_at = now + effective_ttl`
- `refresh_at = expires_at - effective_refresh_before` (becomes `now` when
  `refresh_before >= ttl`, so the client rotates at its next check)
- `overlap_until = rotation time + effective_overlap`

## 8. Storage

`sql/postgres/57-create-sys-device-auth.sql` (MySQL mirror:
`sql/mysql/57-create-sys-device-auth.sql`):

| Table | Contents |
|---|---|
| `sys_device` | `id`, `tenant_id`, `name`, `status` (`active`/`revoked`), `scopes` jsonb, `approved_by`, `current_key_version`, duration overrides, `refresh_at`, `expires_at`, `last_used_at`, timestamps |
| `sys_device_key` | Per `(device_id, version)`: client/server public keys, sealed server private keys, `status` (`active`/`retired`/`revoked`), `not_before`, `expires_at`, `overlap_until` |
| `sys_device_pair` | Pending/approved/consumed pairing: `device_code_hash`, `user_code`, client keys, server keys + sealed privates, tenant, scopes, overrides, `approved_by`, `approved_at`, `expires_at`, `consumed_at` |
| `sys_device_nonce` | Replay cache: `(device_id, nonce)` primary key + `expires_at`; expired rows are deleted lazily on each recorded nonce |

The admin role receives `device:read` and `device:write` in `sql/postgres/49-init-platform-tenant.sql`,
`sql/postgres/prod/51-seed-admin-rbac.sql`, and the idempotent grant at the end of
`sql/postgres/57-create-sys-device-auth.sql`.

## 9. CLI and another-language client

`backend device <subcommand>` (credential path from `--credential` or `LAZYCAT_DEVICE_FILE`):

```sh
backend device enroll  --server http://127.0.0.1:8080 --name findaily-price
backend device status
backend device rotate
backend device auto-rotate --interval-secs 300
backend device sign   --method POST --path /api/findaily/v2/.../price --body '{"buy":1}'
backend device call   --method POST --path /api/findaily/v2/.../price --body '{"buy":1}'
```

`sign` prints the five request headers as `name: value` lines; `call` sends the signed request,
verifies the server response signature when present, and prints status and body.

To implement another client (Python, Node, …):

1. Generate Ed25519 and X25519 key pairs; keep the raw 32-byte private keys in a `0600` file.
2. Base64url-no-pad encode all public keys, nonces, and signatures (no padding).
3. Implement the pairing calls in §3, including X25519 ECDH + HKDF-SHA256 and AES-256-GCM with
   `nonce(12) || ct+tag`.
4. Sign each request per §4 and verify response signatures with `server_sign_pub`.
5. Rotate when `now >= refresh_at`: generate new keys, sign `POST /api/oauth/v1/device/rotate`
   with the old key, verify/decrypt the envelope, and replace the credential file atomically.
6. Treat `401 device key expired` as "re-enroll"; rotate proactively before that.

## 10. Limits

- Proof of possession of a software key; no TPM/Secure Enclave attestation.
- Concurrent rotate with the same (stale) key is rejected with `409`: the device row is locked
  (`SELECT ... FOR UPDATE`) and the signer must still be the current key version. The client
  reloads its credential and retries.
- Pairing start is public: expired pairs are cleaned up lazily and a coarse global cap
  (600 pairs per 10 minutes) returns `429`. Per-IP limiting belongs at the edge if abuse appears.
- Credential files are protected by filesystem permissions only; a leaked file can impersonate
  the device until revoked via admin.
