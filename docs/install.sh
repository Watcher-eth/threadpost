#!/bin/sh
# Collab Core installer. No sudo, Git, shell startup edits or provider credentials.
set -eu
install_collab() {
  umask 077
  digest=e1c35e1fc55d88262f3b249bc2d130087e6ef0c1b80ab017bafbc9d832538c2c
  command -v python3 >/dev/null || { echo 'Install Python 3 first.' >&2; exit 1; }
  dest="$HOME/.local/share/collab-core"
  bin="$HOME/.local/bin/collab"
  mkdir -p "$dest" "$HOME/.local/bin"
  tmp=$(mktemp -d "$dest/.install.XXXXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  echo 'Installing Collab Core…'
  curl -qfsSL --proto '=https' --proto-redir '=https' --max-time 60 \
    "https://watcher-eth.github.io/threadpost/core.tar.gz?v=$digest" -o "$tmp/core.tar.gz"
  python3 -I - "$tmp" "$digest" "$bin" <<'PY'
from pathlib import Path
import hashlib, os, shlex, sys, tarfile
tmp = Path(sys.argv[1])
digest = sys.argv[2]
target = Path(sys.argv[3])
bundle = tmp / "core.tar.gz"
if hashlib.sha256(bundle.read_bytes()).hexdigest() != digest:
    sys.exit("Package checksum mismatch. Nothing installed. Retry after the site finishes updating.")
base = tmp.parent
if target.is_symlink() or target.exists():
    if not target.is_symlink() or Path(os.readlink(target)).parent.parent != base:
        sys.exit("Existing collab command left untouched. Resolve the name conflict before installing.")
stage = tmp / "app"
stage.mkdir()
with tarfile.open(bundle) as archive:
    for item in archive:
        if not item.isfile() or Path(item.name).is_absolute() or ".." in Path(item.name).parts:
            sys.exit("Invalid package.")
        path = stage / item.name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(archive.extractfile(item).read())
        path.chmod(item.mode & 0o700)
launcher = stage / "cli"
launcher.write_text('#!/bin/sh\nexec python3 -I -B ' + shlex.quote(str(base / digest / "setup.py")) + ' "$@"\n')
launcher.chmod(0o700)
release = base / digest
if not release.exists():
    stage.rename(release)
link = tmp / "cli"
link.symlink_to(release / "cli")
os.replace(link, target)
PY
  echo "Installed $bin"
  if [ "${1:-}" = --install-only ]; then
    return
  elif [ "$#" -gt 0 ]; then
    "$bin" "$@"
  elif ( : </dev/tty ) 2>/dev/null; then
    "$bin" setup </dev/tty
  else
    echo "Run $bin setup in a terminal, or use $bin --help for headless setup."
  fi
}
install_collab "$@"
