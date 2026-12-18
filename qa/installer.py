"""Verify the actual signed release, tamper rejection and unattended upgrades."""
from pathlib import Path
import os
import subprocess as sp
import tempfile
import sys

assert __debug__
root = Path(__file__).resolve().parents[1]
script = root / "docs/install.sh"
assets=Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as d:
    home = Path(d) / "private home"
    home.mkdir()
    curl = Path(d) / "curl"
    curl.write_text("""#!/bin/sh
for arg do
    case "$arg" in https:*) name=${arg##*/};; esac
    dest=$arg
done
cp "$ASSETS/$name" "$dest"
case "$name" in
  collab-*) if [ "$BAD" = binary ]; then echo INVALID >> "$dest"; fi;;
  SHA256SUMS) if [ "$BAD" = manifest ]; then echo INVALID >> "$dest"; fi;;
esac
""")
    curl.chmod(0o700)
    env = {"HOME": str(home), "PATH": d + ":" + os.defpath, "ASSETS":str(assets)}
    cli = home / ".local/bin/collab"
    def install(bad=""):
        return sp.run(["sh", script, "--install-only"], cwd=d,
                      env=dict(env,BAD=bad), capture_output=True)
    for bad in ["binary","manifest"]:
        assert install(bad).returncode != 0 and not cli.exists()
    assert install().returncode == 0
    assert install().returncode == 0
    assert install("manifest").returncode != 0
    assert sp.check_output([cli, "--version"], env=env)==b"collab 0.8.0-alpha\n"
    sp.run([cli,"init","disposable"],cwd=d,env=env,check=True,stdout=sp.DEVNULL)
    assert install().returncode==0
    assert len(sp.check_output([cli,"list","disposable"],env=env))>10
    cli.unlink()
    cli.write_text("existing command")
    assert install().returncode != 0 and cli.read_text() == "existing command"
    print("PASS signed install, tamper rejection, profile retention and command conflict")
