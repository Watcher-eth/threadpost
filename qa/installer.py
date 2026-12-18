"""Offline installer smoke test. Never touches the user's home or Docker."""
from pathlib import Path
import hashlib
import os
import subprocess
import tempfile
import sys

root = Path(__file__).resolve().parents[1]
script = root / "docs/install.sh"
bundle = root / "docs/core.tar.gz"
assert hashlib.sha256(bundle.read_bytes()).hexdigest() in script.read_text()
with tempfile.TemporaryDirectory() as d:
    home = Path(d) / "private home"
    home.mkdir()
    curl = Path(d) / "curl"
    curl.write_text('#!/bin/sh\nfor dest do :; done\ncp "$PACKAGE" "$dest"\n')
    curl.chmod(0o700)
    env = {"HOME": str(home), "PATH": d + ":" + os.defpath + ":" + str(Path(sys.executable).parent)}
    cli = home / ".local/bin/collab"

    def install(package):
        return subprocess.run(["sh", script, "--install-only"], cwd=d,
                              env=dict(env, PACKAGE=str(package)), capture_output=True)

    assert install(script).returncode != 0 and not cli.exists()
    assert install(bundle).returncode == 0
    assert install(bundle).returncode == 0
    subprocess.run([cli, "--help"], cwd=d, env=env, check=True, stdout=subprocess.DEVNULL)
    cli.unlink()
    cli.write_text("existing command")
    assert install(bundle).returncode != 0 and cli.read_text() == "existing command"
    print("PASS checksum mismatch, isolated install, reinstall, conflict protection")
