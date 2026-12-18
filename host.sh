#!/bin/sh
# One named container and volume for a single synthetic collaboration.
set -eu
cd "$(dirname "$0")"
bind=${1:-127.0.0.1}
case "$bind" in ''|*[!0-9.]*|0.0.0.0) echo 'Specify a loopback or private IPv4 address' >&2; exit 1;; esac
case "$bind" in
  127.0.0.1|10.*|192.168.*|172.1[6-9].*|172.2[0-9].*|172.3[01].*) ;;
  *) echo 'Only loopback or private IPv4 bindings are supported' >&2; exit 1;;
esac
docker build -t collab-core:local .
docker run -d --name collab-core --restart unless-stopped -v collab-data:/data \
  -p "$bind:2222:2222" collab-core:local
for i in 1 2 3 4 5; do
  if key=$(docker exec collab-core core key 2>/dev/null) && [ -n "$key" ]; then
    if [ "$bind" = 127.0.0.1 ]; then
      config=$(sh join.sh "$bind" "$key")
      member=$(printf '%s\n' "$config" | sed -n '2p')
      if docker exec collab-core core invite local writer "$member"; then
        echo 'Local writer ready. Add this to your isolated MCP client:'
        printf '%s\n' "$config" | tail -1
      else
        echo 'Host started. Verify the local membership before connecting.' >&2
        exit 1
      fi
      exit 0
    fi
    echo 'Send this join command to your teammates over a trusted channel:'
    echo "sh join.sh $bind $key"
    exit 0
  fi
  sleep 1
done
echo 'Host not ready. Check docker logs collab-core.' >&2
exit 1
