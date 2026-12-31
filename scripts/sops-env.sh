#!/usr/bin/env bash
set -euo pipefail
umask 077

DEFAULT_RECIPIENT='age1vj3cntemq6gmd4yaqfzwtn7427hd5t0wda8jg50zvpq8wyq88caq5f8jz0'
RECIPIENT="${SOPS_AGE_RECIPIENT:-$DEFAULT_RECIPIENT}"

usage() {
  cat <<'EOF'
Usage:
  scripts/sops-env.sh decrypt <env.enc> [out.env]
  scripts/sops-env.sh encrypt <plain.yaml> [out.enc]
  scripts/sops-env.sh keys <env.enc>
  scripts/sops-env.sh edit <env.enc>

Environment:
  SOPS_AGE_KEY_FILE     path to age private key (preferred)
  SOPS_AGE_KEY_CONTENT  age private key content (if no file)
  SOPS_AGE_RECIPIENT    optional public key override for encryption
EOF
}

need_sops_key() {
  if [[ -z "${SOPS_AGE_KEY_FILE:-}" && -z "${SOPS_AGE_KEY_CONTENT:-}" ]]; then
    echo "Error: set SOPS_AGE_KEY_FILE or SOPS_AGE_KEY_CONTENT" >&2
    exit 1
  fi
}

yaml_to_env() {
  local input=$1 output=$2
  python3 - "$input" "$output" <<'PY'
import sys
from pathlib import Path
import yaml

src, dst = sys.argv[1], sys.argv[2]
data = yaml.safe_load(Path(src).read_text()) or {}
if not isinstance(data, dict):
    raise SystemExit("decrypted YAML must be a flat mapping")

lines = []
for key, value in data.items():
    if value is None:
        value = ''
    if isinstance(value, bool):
        value = 'true' if value else 'false'
    s = str(value)
    if s == '' or any(c in s for c in ' \t"#$\`\\') or '\n' in s:
        s = '"' + s.replace('\\', '\\\\').replace('"', '\\"') + '"'
    lines.append(f'{key}={s}')

Path(dst).write_text('\n'.join(lines) + '\n')
PY
  chmod 600 "$output"
}

case "${1:-}" in
  decrypt)
    enc="${2:?usage: scripts/sops-env.sh decrypt <env.enc> [out.env]}"
    out="${3:-${enc%.enc}.env}"
    need_sops_key
    tmp="$(mktemp)"
    trap 'rm -f "$tmp"' EXIT
    sops --decrypt --input-type yaml --output-type yaml "$enc" > "$tmp"
    yaml_to_env "$tmp" "$out"
    echo "Wrote $out"
    ;;
  encrypt)
    plain="${2:?usage: scripts/sops-env.sh encrypt <plain.yaml> [out.enc]}"
    out="${3:-${plain%.yaml}.enc}"
    tmp="$(mktemp)"
    trap 'rm -f "$tmp"' EXIT
    sops --encrypt --input-type yaml --output-type yaml \
      --filename-override "$out" --age "$RECIPIENT" "$plain" > "$tmp"
    mv "$tmp" "$out"
    chmod 600 "$out"
    echo "Wrote $out"
    ;;
  keys)
    enc="${2:?usage: scripts/sops-env.sh keys <env.enc>}"
    need_sops_key
    tmp="$(mktemp)"
    trap 'rm -f "$tmp"' EXIT
    sops --decrypt --input-type yaml --output-type yaml "$enc" > "$tmp"
    python3 - "$tmp" <<'PY'
import sys
import yaml
data = yaml.safe_load(open(sys.argv[1])) or {}
for key in data:
    print(key)
PY
    ;;
  edit)
    enc="${2:?usage: scripts/sops-env.sh edit <env.enc>}"
    need_sops_key
    exec sops "$enc"
    ;;
  *)
    usage
    exit 1
    ;;
esac