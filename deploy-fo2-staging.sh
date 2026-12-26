#!/usr/bin/env bash
set -euo pipefail

# Run from inside the fo2web Git repository.
#   ./deploy-fo2-staging.sh                 # server image only
#   ./deploy-fo2-staging.sh --with-wasm     # server image + locally built WASM

VPS="root@188.245.37.26"
SSH_KEY="$HOME/.ssh/hetzner_fo2"
COMPOSE="compose.flatout.staging.yml"
WITH_WASM=false

case "${1:-}" in
  "") ;;
  --with-wasm) WITH_WASM=true ;;
  *) echo "Usage: $0 [--with-wasm]" >&2; exit 2 ;;
esac

ROOT="$(git rev-parse --show-toplevel)"
git -C "$ROOT" fetch origin master
SHA="$(git -C "$ROOT" rev-parse origin/master)"
IMAGE="ghcr.io/metammodern/fo2web-rs:sha-$SHA"
SSH=(ssh -i "$SSH_KEY" -o IdentitiesOnly=yes)
SCP=(scp -i "$SSH_KEY" -o IdentitiesOnly=yes)

echo "Staging image: $IMAGE"

# Pull before making any configuration changes; fail safely if CI is not ready.
"${SSH[@]}" "$VPS" "docker pull '$IMAGE'"

RELEASE_PATH=""
if "$WITH_WASM"; then
  WASM="$ROOT/recomp/out/web/nfsu2.wasm"
  JSON="$ROOT/recomp/out/web/nfsu2.json"
  [[ -s "$WASM" && -s "$JSON" ]] || {
    echo "Missing/empty WASM or JSON in recomp/out/web" >&2
    exit 1
  }

  # Keep every release immutable, including multiple WASMs built from one commit.
  WASM_HASH="$(shasum -a 256 "$WASM" | awk '{print $1}')"
  JSON_HASH="$(shasum -a 256 "$JSON" | awk '{print $1}')"
  RELEASE_NAME="staging-${SHA:0:12}-${WASM_HASH:0:16}"
  RELEASE_PATH="/srv/flatout/module/releases/$RELEASE_NAME"
  echo "Uploading verified local WASM ($WASM_HASH)"

  TMP="$("${SSH[@]}" "$VPS" 'mktemp -d /srv/flatout/module/releases/.upload-XXXXXXXX')"
  "${SCP[@]}" "$WASM" "$JSON" "$VPS:$TMP/"

  # Verify byte-for-byte transfer and atomically publish a new release directory.
  "${SSH[@]}" "$VPS" bash -s -- "$TMP" "$RELEASE_PATH" "$WASM_HASH" "$JSON_HASH" <<'REMOTE_UPLOAD'
set -euo pipefail
TMP="$1"; RELEASE_PATH="$2"; WASM_HASH="$3"; JSON_HASH="$4"
check_hashes() {
  [[ "$(sha256sum "$1/nfsu2.wasm" | awk '{print $1}')" == "$WASM_HASH" ]]
  [[ "$(sha256sum "$1/nfsu2.json" | awk '{print $1}')" == "$JSON_HASH" ]]
}
if ! check_hashes "$TMP"; then
  echo 'ERROR: Uploaded WASM or JSON failed SHA-256 verification' >&2
  exit 1
fi
chmod 755 "$TMP"
chmod 644 "$TMP/nfsu2.wasm" "$TMP/nfsu2.json"
if [[ -e "$RELEASE_PATH" ]]; then
  if ! check_hashes "$RELEASE_PATH"; then
    echo 'ERROR: Release directory exists with different content' >&2
    exit 1
  fi
  rm -rf -- "$TMP"
else
  mv -- "$TMP" "$RELEASE_PATH"
fi
echo "WASM published at $RELEASE_PATH"
REMOTE_UPLOAD
fi

# ssh transports a command string rather than an argv array, so an empty
# argument disappears. Use a sentinel when this is a server-only deployment.
RELEASE_ARG="${RELEASE_PATH:-__KEEP_CURRENT_WASM__}"
"${SSH[@]}" "$VPS" bash -s -- "$IMAGE" "$RELEASE_ARG" "$SHA" "$COMPOSE" <<'REMOTE_DEPLOY'
set -euo pipefail
IMAGE="$1"; RELEASE_PATH="$2"; SHA="$3"; COMPOSE="$4"
[[ "$RELEASE_PATH" == "__KEEP_CURRENT_WASM__" ]] && RELEASE_PATH=""
cd /srv/flatout
BACKUP=".env.staging.before-${SHA:0:7}-$(date +%Y%m%d-%H%M%S)"
cp .env.staging "$BACKUP"
echo "Saved config backup: /srv/flatout/$BACKUP"

grep -q '^FLATOUT_IMAGE=' .env.staging || {
  echo 'ERROR: FLATOUT_IMAGE missing from .env.staging' >&2; exit 1;
}
sed -i "s|^FLATOUT_IMAGE=.*|FLATOUT_IMAGE=$IMAGE|" .env.staging
if [[ -n "$RELEASE_PATH" ]]; then
  grep -q '^NFSU2_WASM=' .env.staging || {
    echo 'ERROR: NFSU2_WASM missing from .env.staging' >&2; exit 1;
  }
  sed -i "s|^NFSU2_WASM=.*|NFSU2_WASM=/module/releases/$(basename "$RELEASE_PATH")/nfsu2.wasm|" .env.staging
fi

docker compose --env-file .env.staging -f "$COMPOSE" config --quiet
docker compose --env-file .env.staging -f "$COMPOSE" up -d

echo 'Running image:'
docker inspect flatout-staging-server-1 --format '{{.Config.Image}}'
echo 'Configured WASM:'
grep '^NFSU2_WASM=' .env.staging

mkdir -p /srv/flatout/logs
LOG="/srv/flatout/logs/staging-${SHA:0:7}-$(date +%Y%m%d-%H%M%S).log"
echo "Recording full logs to $LOG"
echo 'Reproduce the race, then Ctrl+C to stop logging; the container keeps running.'
docker logs -f --timestamps --since 2m flatout-staging-server-1 2>&1 | tee "$LOG"
REMOTE_DEPLOY
