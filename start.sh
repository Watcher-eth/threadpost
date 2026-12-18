#!/bin/sh
# No public listener. A private HTTPS proxy can forward to this loopback port.
set -eu
cd "$(dirname "$0")"
name=collab-portal
origin=${1:-http://127.0.0.1:8787}
if [ "$origin" = team ]; then
  printf 'Private HTTPS address (e.g. https://collab.example.com): '
  read -r origin
  origin=${origin%/}
  case "$origin" in
    https://?*) ;;
    *) echo 'Team links require a private HTTPS address.' >&2; exit 1;;
  esac
fi
case "$origin" in
  https://*) case "${origin#https://}" in
    *[!A-Za-z0-9.:-]*) echo 'Use only the HTTPS origin without a path.' >&2; exit 1;;
  esac;;
esac
if ! docker container inspect "$name" >/dev/null 2>&1; then
  case "$origin" in
    http://127.0.0.1:8787|https://?*) ;;
    *) echo 'Use a private HTTPS origin without a trailing slash' >&2; exit 1;;
  esac
  docker build -t collab-core:local .
  docker run -d --name "$name" --restart unless-stopped --user 10001:10001 \
    --cap-drop=ALL --security-opt=no-new-privileges --pids-limit=160 \
    -v collab-data:/data -p 127.0.0.1:8787:8787 -e COLLAB_CONTAINER=1 \
    -e "CORE_ORIGIN=$origin" collab-core:local collab portal /data/log/events.db serve "$origin" >/dev/null
else
  docker start "$name" >/dev/null
  if [ "$#" -gt 0 ] && [ "$(docker exec "$name" printenv CORE_ORIGIN)" != "$origin" ]; then
    echo 'Existing host uses a different origin. See README for changing it.' >&2; exit 1
  fi
fi
echo 'Private dashboard (30 minutes). Keep this link to yourself. Rerun sh start.sh to renew.'
docker exec "$name" sh -c 'exec collab portal /data/log/events.db admin "$CORE_ORIGIN"'
