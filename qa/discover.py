"""Offline registration smoke tests on macOS, with disposable synthetic data only."""

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from profiles import BASE


def discover(binary, client, host, root):
    db = root / "synthetic.db"
    home = root / "home"
    home.mkdir()
    cwd = root / "empty"
    cwd.mkdir()
    env = dict(
        BASE,
        HOME=str(home),
        CFFIXED_USER_HOME=str(home),
        TMPDIR=str(root),
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_CACHE_HOME=str(home / ".cache"),
        TERM="dumb",
    )
    parents = " ".join(f'(literal "{d}")' for d in client.parents)
    policy = f"""(version 1)(allow default)
    (deny network*)
    (deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc"))
    (deny file-read* (subpath "/Users") (subpath "/Volumes") (subpath "/private/tmp") (subpath "/private/var/folders"))
    (allow file-read-metadata {parents} (literal "/private/tmp"))
    (allow file-read* (subpath "{root}") (subpath "{client.parent}") (literal "{binary}"))
    (deny file-write*)
    (allow file-write* (subpath "{root}") (literal "/dev/null") (subpath "/dev/fd"))"""
    if any(c in str(client) + str(binary) for c in '"\\\n') or client.parent == Path(
        "/"
    ):
        raise ValueError("use a dedicated CLI installation directory")
    subprocess.run(
        [binary, "grant", db, "demo", "probe", "writer"], check=True, env=env
    )
    args = ["mcp", str(db), "demo", "probe"]

    def run(*cmd):
        result = subprocess.run(
            ["/usr/bin/sandbox-exec", "-p", policy, client, "mcp", *cmd],
            capture_output=True,
            stdin=subprocess.DEVNULL,
            timeout=30,
            cwd=cwd,
            env=env,
        )
        output = (result.stdout + result.stderr).decode(errors="replace").lower()
        print(
            host,
            cmd[0],
            result.returncode,
            [
                x
                for x in (
                    "threadpost",
                    "query",
                    "publish",
                    "subscribe",
                    "login",
                    "auth",
                    "not permitted",
                    "error",
                    "disabled",
                    "enabled",
                    "failed",
                    "denied",
                )
                if x in output
            ],
        )
        return result.returncode == 0, output

    if host == "antigravity":
        added, _ = run("add", "threadpost", str(binary), *args)
        ok, out = run("list")
        return added and ok and "threadpost" in out
    folder = home / ".cursor"
    folder.mkdir()
    (folder / "mcp.json").write_text(
        json.dumps(
            {"mcpServers": {"threadpost": {"command": str(binary), "args": args}}}
        )
    )
    run("enable", "threadpost")
    ok, out = run("list-tools", "threadpost")
    return ok and all(x in out for x in ("query", "publish", "subscribe"))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("binary", type=Path)
    p.add_argument("host", choices=["cursor", "antigravity"])
    p.add_argument("client", type=Path)
    a = p.parse_args()
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        if not discover(a.binary.resolve(), a.client.resolve(), a.host, Path(tmp)):
            raise SystemExit("Discovery not confirmed")
