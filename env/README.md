# Environment / SOPS files

- `env/secrets.prod.enc` — SOPS-encrypted template (YAML). Values are
  `CHANGE_ME`. Commit-safe; only the age private key can decrypt it.
- `env/secrets.prod.env` — local decrypted dotenv template, generated from the
  encrypted file. **Gitignored** (`env/*.env`) and should be `600`. Do not commit.
- `env/secrets.prod.env.example` — committed example with the same keys and
  `CHANGE_ME` values.
- `.sops.yaml` — age recipient for `env/*.enc` and `secrets/*.enc.yaml`.

The encrypted file that was pasted into chat appeared corrupt (SOPS MAC/IV
base64 validation failed), so this is a fresh template, not a decryption of that
file. To use real values, fill the template or provide a complete/correct
encrypted file.

## Commands

Decrypt to a local dotenv file (does not rely on
`sops --output-type dotenv`, which can wrap YAML as `data=...`):

```bash
SOPS_AGE_KEY_FILE=/secure/path/age-key.txt \
  scripts/sops-env.sh decrypt env/secrets.prod.enc env/secrets.prod.env
```

Or with the key content:

```bash
SOPS_AGE_KEY_CONTENT="$SOPS_AGE_KEY_CONTENT" \
  scripts/sops-env.sh decrypt env/secrets.prod.enc env/secrets.prod.env
```

Encrypt a plaintext YAML file (`KEY: VALUE` per line) to a new SOPS file:

```bash
scripts/sops-env.sh encrypt env/secrets.prod.yaml env/secrets.prod.enc
```

Edit the encrypted file in place (requires the age key):

```bash
SOPS_AGE_KEY_FILE=/secure/path/age-key.txt sops env/secrets.prod.enc
```

List key names only (no values):

```bash
scripts/sops-env.sh keys env/secrets.prod.enc
```

`SOPS_AGE_RECIPIENT` can override the public key in `.sops.yaml` for encryption.
For decryption, SOPS uses `SOPS_AGE_KEY_FILE` or `SOPS_AGE_KEY_CONTENT`.

## Lazy S3 load

The server/admin build the S3 store with a `Secret` source:
`S3_BUCKET`, `S3_ENDPOINT`, `S3_REGION`, `S3_ACCESS_KEY_ID`/`S3_SECRET_KEY`,
`S3_SESSION_TOKEN`, and `S3_FORCE_PATH_STYLE` are read from env first (non-empty).
Missing values are then fetched from Infisical path `/` and cached into process
env. So `S3_BUCKET` no longer has to be in the process env when Infisical has
it. `storage::S3Store::from_env()` remains env-only for tests/local tools.

## Security

- Never commit `env/secrets.prod.env` or any plaintext `.env`; the repo ignores
  `env/*.env`.
- Never commit the age private key. Keep it outside the repo, e.g.
  `~/.config/sops/age/keys-prod.txt` with mode `600`.
- `env/secrets.prod.enc` is now encrypted with the new age key. The old key
  was shared in chat; treat it as exposed and rotate any real secrets it
  protected.
- The encrypted template contains only `CHANGE_ME` values, not production
  secrets. Fill it through your secret manager/admin UI, not by pasting secrets
  into chat or commits.
- The key list includes both current mono variables and some legacy/optional
  variables from the old file (`AWS_*`, `GRAFANA_*`, `SENTRY_DSN`, `OTEL_*`,
  `OIDC_*`, `COMMAND`, `USE_TOR`, `USE_ALLOY`, etc.). Extra variables are
  harmless but review them before loading. Current mono required additions are
  `DB_DSN` (canonical; `DATABASE_URL` is a legacy fallback only),
  `INTERNAL_EDGE_TOKEN`, `DATA_DIR`, `BUNDLE_FILE`, `SHEET_SOURCE`, `S3_*`,
  and `REDIS_*`/`REDIS_DSN` depending on setup.