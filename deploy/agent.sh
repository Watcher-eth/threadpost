#!/bin/sh
# One private directory per identity. Never put a credential in argv.
set -eu
case "${1:-}" in
  query|subscribe|publish) ;;
  *) echo 'Usage: collab query|subscribe|publish [JSON on stdin]' >&2; exit 2;;
esac
cd "$(dirname "$0")"
case "$1" in
  publish) [ ! -t 0 ] || { echo 'Pass a JSON publication on stdin.' >&2; exit 2; };;
esac
# A curl config contains only the bearer header. Disable user config and proxies.
if [ -t 0 ]; then
  set -- "$1" '{}'
else
  set -- "$1" '@-'
fi
exec curl -q --config ./access.conf --noproxy '*' --proto '=https,http' \
  --connect-timeout 5 --max-time 40 --silent --show-error --fail-with-body \
  -H 'Content-Type: application/json' --data-binary "$2" "$(cat origin)/v1/$1"
