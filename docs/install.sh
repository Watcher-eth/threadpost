#!/bin/sh
# Native Collab Core. No build, sudo, shell startup edits or provider credentials.
set -eu
install_collab() {
  umask 077
  version=v0.8.0
  platform=$(uname -s)
  cpu=$(uname -m)
  case "$platform" in
    Darwin) platform=macos
      if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then cpu=arm64; fi;;
    Linux) platform=linux;;
    *) echo 'Supported platforms are macOS and Linux.' >&2; exit 1;;
  esac
  case "$cpu" in
    aarch64|arm64) cpu=arm64;;
    amd64|x86_64) cpu=x86_64;;
    *) echo 'Supported CPUs are ARM64 and x86-64.' >&2; exit 1;;
  esac
  command -v openssl >/dev/null || { echo 'OpenSSL is needed to verify the download.' >&2; exit 1; }
  dest="$HOME/.local/share/collab-core"
  bin="$HOME/.local/bin/collab"
  mkdir -p "$dest" "$HOME/.local/bin"
  if [ -e "$bin" ] || [ -L "$bin" ]; then
    case "$(readlink "$bin" || true)" in
      "$dest"/*/cli|"$dest"/*/collab) ;;
      *) echo 'Existing collab command left untouched.' >&2; exit 1;;
    esac
  fi
  tmp=$(mktemp -d "$dest/.install.XXXXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  cat > "$tmp/key" <<'KEY'
-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEneqFw4BgXpLw8VRUNru5LQtOLueW
RnGr7f1sS1OXwisu0+wJza3CzRLi5CaRTbEfbwtEv6ZQFfIVXTIuXCrHNQ==
-----END PUBLIC KEY-----
KEY
  base="https://github.com/Watcher-eth/threadpost/releases/download/$version"
  asset="collab-$version-$platform-$cpu"
  echo "Installing Collab Core $version for $platform $cpu"
  for file in SHA256SUMS SHA256SUMS.sig "$asset"; do
    curl -qfsSL --proto '=https' --proto-redir '=https' --retry 2 --max-time 120 "$base/$file" -o "$tmp/$file"
  done
  openssl dgst -sha256 -verify "$tmp/key" -signature "$tmp/SHA256SUMS.sig" "$tmp/SHA256SUMS" >/dev/null
  expected=$(awk -v name="$asset" '$2 == name {print $1}' "$tmp/SHA256SUMS")
  verify() {
    actual=$(openssl dgst -sha256 -r "$1" | awk '{print $1}')
    [ -n "$expected" ] && [ "$actual" = "$expected" ] || { echo 'Checksum mismatch.' >&2; exit 1; }
  }
  verify "$tmp/$asset"
  release="$dest/$version-$expected"
  if [ ! -e "$release" ]; then
    mkdir "$tmp/release"
    mv "$tmp/$asset" "$tmp/release/collab"
    chmod 700 "$tmp/release/collab"
    mv "$tmp/release" "$release"
  fi
  verify "$release/collab"
  "$release/collab" --version
  ln -s "$release/collab" "$tmp/command"
  mv -f "$tmp/command" "$bin"
  echo "Installed $bin"
  if [ "${1:-}" = --install-only ]; then
    return
  elif [ "${1:-}" = join ] && { [ "$#" -eq 1 ] || { [ "$#" -eq 2 ] && [ "$2" = --broker ]; } || { [ "$#" -eq 3 ] && [ "$2" = --app ]; }; }; then
    "$bin" "$@" </dev/tty
  elif [ "$#" -gt 0 ]; then
    "$bin" "$@"
  elif ( : </dev/tty ) 2>/dev/null; then
    "$bin" setup </dev/tty
  else
    echo "Run $bin setup in a terminal, or $bin --help for headless use."
  fi
}
install_collab "$@"
