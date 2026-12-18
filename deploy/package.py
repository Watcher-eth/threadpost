"""Build the small Pages distribution using only tracked runtime inputs."""
import gzip
import hashlib
import io
from pathlib import Path
import re
import tarfile

root = Path(__file__).resolve().parents[1]
files = ["LICENSE", "setup.py", "start.sh", "Dockerfile", ".dockerignore",
         "Cargo.toml", "Cargo.lock", "deploy/agent.sh", "deploy/core", "deploy/sshd_config",
         "portal/index.html", "portal/app.js", "portal/app.css"]
files += sorted(str(p.relative_to(root)) for p in (root / "src").glob("*.rs"))
buf = io.BytesIO()
with tarfile.open(fileobj=buf, mode="w") as archive:
    for name in files:
        data = (root / name).read_bytes()
        info = tarfile.TarInfo(name)
        info.size = len(data)
        info.mode = 0o755 if name.endswith(".sh") or name == "deploy/core" else 0o644
        archive.addfile(info, io.BytesIO(data))
payload = gzip.compress(buf.getvalue(), mtime=0)
digest = hashlib.sha256(payload).hexdigest()
(root / "docs/core.tar.gz").write_bytes(payload)
script = root / "docs/install.sh"
script.write_text(re.sub(r'^  digest=.*$', '  digest=' + digest, script.read_text(), flags=re.M))
print(len(payload), digest)
