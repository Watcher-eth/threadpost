#!/bin/sh
# Run locally. Pin the host key received directly from the administrator.
set -eu
umask 077
host=${1:-}
key=${2:-}
case "$host" in ''|[!a-zA-Z0-9]*|*[!a-zA-Z0-9.-]*) echo 'Expected a hostname or IPv4 address' >&2; exit 1;; esac
case "$key" in *[!A-Za-z0-9+/]*|'') echo 'Expected the output of core key' >&2; exit 1;; esac
[ "${#key}" = 68 ] && printf 'ssh-ed25519 %s\n' "$key" | ssh-keygen -lf - >/dev/null || exit 1
dir="$HOME/.local/share/collab/$host"
case "$dir" in *[!a-zA-Z0-9_./-]*) echo 'Use a simple home path without spaces' >&2; exit 1;; esac
mkdir -p "$dir"
if [ -f "$dir/known_hosts" ]; then
  grep -Fxq "[$host]:2222 ssh-ed25519 $key" "$dir/known_hosts" || { echo 'Host key changed. Verify with the owner.' >&2; exit 1; }
else
  printf '[%s]:2222 ssh-ed25519 %s\n' "$host" "$key" > "$dir/known_hosts"
fi
if [ ! -f "$dir/member" ]; then ssh-keygen -q -t ed25519 -N '' -C member -f "$dir/member"; fi
cat > "$dir/config" <<END
Host core
  HostName $host
  Port 2222
  User member
  IdentityFile $dir/member
  IdentityAgent none
  IdentitiesOnly yes
  BatchMode yes
  RequestTTY no
  StrictHostKeyChecking yes
  GlobalKnownHostsFile /dev/null
  UserKnownHostsFile $dir/known_hosts
END
echo 'Send only this public key to the host administrator:'
cut -d' ' -f2 "$dir/member.pub"
echo 'After approval, use this stdio MCP server configuration:'
printf '{"mcpServers":{"collab":{"command":"ssh","args":["-F","%s/config","core"]}}}\n' "$dir"
