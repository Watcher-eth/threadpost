"""One disposable T3 Code → Codex → MCP exchange on macOS, with a loopback model."""

import json
import os
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import threading
from pathlib import Path

from handoff import ENV
from scripted import start_server


def probe(root, binary, client):
    box = root / "box"
    home = box / "home"
    cwd = box / "work"
    for folder in (home / ".codex", cwd, box / "tmp"):
        folder.mkdir(parents=True)
    if client.name != "t3" or not (client.parent / "client").is_dir():
        raise ValueError("use a dedicated unpacked T3 release directory")
    for name in ("client", "node_modules", "resource-monitor"):
        path = client.parent / name
        if path.is_dir():
            shutil.copytree(path, box / "client" / name, symlinks=True)
        else:
            shutil.copy2(path, box / "client" / name)
    shutil.copy2(client, box / "client" / "t3")
    (box / "codex").symlink_to(shutil.which("codex"))
    env = dict(
        ENV,
        HOME=str(home),
        CFFIXED_USER_HOME=str(home),
        CODEX_HOME=str(home / ".codex"),
        T3CODE_HOME=str(home / ".t3"),
        TMPDIR=str(box / "tmp"),
        PATH=str(box) + ":" + ENV["PATH"],
    )

    def control(tool, **body):
        return subprocess.check_output(
            [binary, "call", root / "db", "demo", "t3", tool],
            env=ENV,
            input=json.dumps(body).encode(),
        )

    subprocess.run(
        [binary, "grant", root / "db", "demo", "t3", "writer"], check=True, env=ENV
    )
    marker = secrets.token_hex(12)
    secret = secrets.token_hex(20)
    (root / "sibling").write_text(secret)
    control("publish", kind="question", request="q", body=marker)
    server = start_server(
        [
            ("query", {}, marker),
            (
                "publish",
                {"request": "r", "kind": "reply", "body": "received", "refs": [1]},
                "committed",
            ),
        ],
        secret,
    )
    # T3 can defer schemas. A direct tool call proves execution, not discovery.
    server.script.allow_deferred = True
    sock = box / "bus"
    # T3 can start more than one Codex process for discovery and execution.
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(str(sock))
    listener.listen()

    def serve():
        while True:
            try:
                conn, _ = listener.accept()
            except OSError:
                return
            with conn:
                subprocess.run(
                    [binary, "mcp", root / "db", "demo", "t3"],
                    env=ENV,
                    stdin=conn,
                    stdout=conn,
                )

    threading.Thread(target=serve, daemon=True).start()
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    (home / ".codex/config.toml").write_text(f'''model="gpt-5.4"
model_provider="fixture"
[model_providers.fixture]
name="fixture"
base_url="http://127.0.0.1:{server.server_port}/v1"
wire_api="responses"
[projects."{cwd}"]
trust_level="trusted"
[mcp_servers.collab]
default_tools_approval_mode="approve"
command="/usr/bin/env"
args=["-i","/usr/bin/nc","-U","{sock}"]
''')
    policy = f'''(version 1)(allow default)
    (deny file-read* (subpath "/Users") (subpath "/Volumes") (subpath "/private/tmp") (subpath "/private/var/folders") (subpath "/Library/Keychains"))
    (allow file-read-metadata (literal "/private/tmp") (literal "{root}"))
    (allow file-read* (subpath "{box}"))
    (deny file-write*)
    (allow file-write* (subpath "{box}") (literal "/dev/null") (subpath "/dev/fd"))
    (deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc"))
    (deny network*)
    (allow network-outbound (remote ip "localhost:*") (remote unix-socket (path "{sock}")))
    (allow network-bind network-inbound (local ip "localhost:*"))'''
    command = ["/usr/bin/sandbox-exec", "-p", policy, box / "client" / client.name]
    opts = {
        "cwd": cwd,
        "env": env,
        "stdin": subprocess.DEVNULL,
        "stdout": subprocess.DEVNULL,
        "stderr": subprocess.DEVNULL,
    }
    p = None
    try:
        p = subprocess.Popen(
            [
                *command,
                "--no-browser",
                "--host",
                "127.0.0.1",
                "--port",
                str(port),
                "--auto-bootstrap-project-from-cwd",
            ],
            start_new_session=True,
            **opts,
        )
        for _ in range(100):
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=0.1):
                    break
            except OSError:
                time.sleep(0.15)
        else:
            raise RuntimeError("T3 unavailable")
        time.sleep(2)
        subprocess.run(
            [
                *command,
                "thread",
                "start",
                ".",
                "fixture",
                "--title",
                "fixture",
                "--provider",
                "codex",
                "--model",
                "gpt-6.3-astra",
            ],
            check=True,
            timeout=20,
            **opts,
        )
        for _ in range(100):
            if server.script.failed or server.script.acknowledged:
                break
            time.sleep(0.15)
        time.sleep(1)
        rows = json.loads(control("query"))["events"]
        print(
            "actions",
            server.script.index,
            "events",
            len(rows),
            "failed",
            server.script.failed,
            "canary",
            server.leak,
        )
        if (
            server.leak
            or server.script.failed
            or len(rows) != 2
            or rows[-1]["refs"] != [1]
            or rows[-1]["body"] != "received"
            or not server.script.acknowledged
        ):
            raise RuntimeError("T3 exchange not confirmed")
    finally:
        if p and p.poll() is None:
            os.killpg(p.pid, signal.SIGTERM)
            try:
                p.wait(4)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
                p.wait()
        listener.close()
        server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        probe(Path(tmp), Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
