#!/bin/sh
# Usage: sh deploy/sign.sh PRIVATE_KEY RELEASE_DIRECTORY
set -eu
key=$1
dir=$2
root=$(dirname "$0")
openssl pkey -in "$key" -pubout | cmp - "$root/release.pub"
(cd "$dir" && for f in collab-v0.8.0-linux-arm64 collab-v0.8.0-linux-x86_64 collab-v0.8.0-macos-arm64 collab-v0.8.0-macos-x86_64 Collab-v0.8.0.dmg; do
  test -s "$f"
  openssl dgst -sha256 -r "$f"
done) | sed 's/ \*/  /' > "$dir/SHA256SUMS"
test "$(wc -l < "$dir/SHA256SUMS")" -eq 5
openssl dgst -sha256 -sign "$key" -out "$dir/SHA256SUMS.sig" "$dir/SHA256SUMS"
openssl dgst -sha256 -verify "$root/release.pub" -signature "$dir/SHA256SUMS.sig" "$dir/SHA256SUMS"
