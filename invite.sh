#!/bin/sh
set -eu
printf 'New member name (letters, digits, _ or -): '
IFS= read -r name
printf 'Role (reader or writer): '
IFS= read -r role
printf 'Member public key from join.sh (one line): '
IFS= read -r key
docker exec collab-core core invite "$name" "$role" "$key"
