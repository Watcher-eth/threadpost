"""Private sibling, malformed contract, link substitution and revoke during a turn."""

import json
import os
from pathlib import Path
import secrets
import socket
import subprocess as sp
import sys
import tempfile
import time

assert __debug__
binary = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    marker = secrets.token_hex(24)
    env = dict(PATH="/usr/bin:/bin", HOME=tmp, PRIVATE_MARKER=marker)
    store = root / ".local/share/collab-core"
    p = store / "profiles/demo/claude"
    reader = store / "profiles/demo/codex"
    public = root / "Draft.ts"
    good = "export interface Draft { active: boolean; }"
    private = root / "private"
    private.write_text(good.replace("boolean", "number"))
    (root / ".env").write_text(marker)

    def cli(*args, body=b""):
        return sp.check_output(
            [binary, *args], cwd=root, env=env, input=body, timeout=10
        )

    def history():
        data = cli("--profile", reader, "query", body=b"{}")
        assert marker.encode() not in data
        return json.loads(data)["events"]

    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = str(sock.getsockname()[1])
    cli("init", "demo", "--port", port)
    service = sp.Popen([binary, "serve", "demo"], cwd=root, env=env)
    try:
        time.sleep(0.4)
        cmd = [
            binary,
            "--profile",
            p,
            "local",
            "qa",
            "--interface",
            "Draft:active",
            "--",
            "/bin/sh",
            "-c",
            'echo "$PRIVATE_MARKER"; echo "$PRIVATE_MARKER" >&2; read -r done',
        ]
        public.write_text(good)
        assert sp.run(
            cmd, cwd=root, env=env, input=b"", capture_output=True, timeout=5
        ).returncode
        public.unlink()
        with sp.Popen(
            cmd, cwd=root, env=env, stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE
        ) as runner:
            try:
                assert runner.stdout.readline().strip() == marker.encode()
                for link in (public.symlink_to, public.hardlink_to):
                    link(private)
                    time.sleep(0.5)
                    public.unlink()
                os.mkfifo(public)
                time.sleep(0.5)
                public.unlink()
                for text in [
                    good + marker,
                    good.replace("boolean", '"' + marker + '"'),
                    good.replace("}", marker + ": string; }"),
                    good * 300,
                ]:
                    public.write_text(text)
                    time.sleep(0.5)
                assert len(history()) == 1
                public.write_text(good)
                time.sleep(0.6)
                public.write_text(good.replace("active:", "active:  "))
                time.sleep(0.5)
                public.unlink()
                time.sleep(0.6)
                rows = history()
                assert [json.loads(e["body"])["state"] for e in rows] == [
                    "started",
                    "draft",
                    "unavailable",
                ]
                cli("revoke", "demo", rows[0]["author"])
                public.write_text(good)
                time.sleep(0.6)
                assert runner.poll() is None
            finally:
                _, err = runner.communicate(b"exit\n", timeout=8)
        assert runner.returncode and b"sharing interrupted" in err
        assert history() == rows
        assert all(
            marker.encode() not in f.read_bytes()
            for f in (store / "hosts/demo").glob("events.db*")
        )
        print(
            "PASS private markers, malformed and oversized drafts, links, FIFO, deduplication, deletion and revocation"
        )
    finally:
        service.terminate()
        service.wait()
