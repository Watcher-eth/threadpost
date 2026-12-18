#!/bin/sh
# A disposable exchange. No provider, network or credentials required after build.
set -eu
umask 077
cd "$(dirname "$0")"
bin=${1:-target/release/collab}
dir=$(mktemp -d)
trap 'rm -f "$dir/events.db" "$dir/events.db-wal" "$dir/events.db-shm" "$dir/events.db-journal"; rmdir "$dir"' EXIT
db=$dir/events.db
for actor in app api; do "$bin" grant "$db" demo "$actor" writer; done
call() { printf '%s\n' "$3" | "$bin" call "$db" demo "$1" "$2"; }
call app publish '{"request":"q1","kind":"question","body":"When can expiresAt be null?"}'
call api query '{"kind":"question"}'
call api publish '{"request":"r1","kind":"reply","refs":[1],"body":"Only for lifetime subscriptions."}'
call app subscribe '{"after":1,"refers_to":1,"wait_ms":500}'
