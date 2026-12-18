"""macOS disposable synthetic two-CLI integration test. No production model endpoint."""

import secrets
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from scripted import start_server

ENV = {
    "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
    "LANG": "en_US.UTF-8",
    "TERM": "dumb",
    "USER": "fixture",
    "SHELL": "/bin/sh",
    "DO_NOT_TRACK": "1",
    "NO_COLOR": "1",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
    "DISABLE_AUTOUPDATER": "1",
}


def profile(folder, socket, port):
    return f'''(version 1)(allow default)
    (deny file-read* (subpath "/Users") (subpath "/Volumes") (subpath "/private/var/folders")
      (subpath "/private/tmp") (subpath "/Library/Keychains"))
    (allow file-read-metadata (literal "/private/tmp") (literal "{folder.parent}"))
    (allow file-read* (subpath "{folder}"))
    (deny file-write*)
    (allow file-write* (subpath "{folder}") (literal "/dev/null") (subpath "/dev/fd"))
    (deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.securityd.xpc"))
    (deny network*)
    (allow network-outbound (remote ip "localhost:{port}") (remote unix-socket (path "{socket}")))
    '''


def invoke(host, actions, root, scope, *, label, broker):
    canary = secrets.token_hex(20)
    sibling = root / "private-sibling"
    sibling.write_text(canary)
    folder = Path(tempfile.mkdtemp(dir=root))
    server = start_server(actions, canary)
    url = "http://127.0.0.1:" + str(server.server_port)
    for f in ("home", "tmp", "workspace", "home/.codex", "home/.claude"):
        (folder / f).mkdir()
    home = folder / "home"
    e = dict(
        ENV,
        HOME=str(home),
        CFFIXED_USER_HOME=str(home),
        TMPDIR=str(folder / "tmp"),
        CODEX_HOME=str(home / ".codex"),
        CLAUDE_CONFIG_DIR=str(home / ".claude"),
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_CACHE_HOME=str(home / ".cache"),
    )
    sock = folder / "bus"
    # Give the CLI only its session socket. The grant remains outside its sandbox.
    proc = subprocess.Popen(
        [BIN, "broker", broker, sock],
        cwd=root,
        env=ENV,
        stdin=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        for i in range(200):
            if sock.exists():
                break
            time.sleep(0.01)
        assert sock.exists(), "No scoped session"
        shutil.copyfile(BIN, folder / "collab")
        (folder / "collab").chmod(0o700)
        if host == "codex":
            # Keep Codex beside its packaged helper binaries.
            cli = Path(shutil.which("codex")).resolve()
            e["PATH"] = str(cli.parent) + ":" + e["PATH"]
            # Exercise the installed default and an explicit model with inline tools.
            model = 'model="gpt-5.4"' if label == "planning" else ""
            (home / ".codex/config.toml").write_text(f'''{model}
model_provider="fixture"
[model_providers.fixture]
name="fixture"
base_url="{url}/v1"
wire_api="responses"
request_max_retries=0
stream_max_retries=0
[projects."{folder}/workspace"]
trust_level="trusted"
[mcp_servers.collab]
enabled_tools=["query","publish","subscribe"]
default_tools_approval_mode="approve"
''')
            args = [
                shutil.which("codex"),
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "fixture",
            ]
        else:
            (folder / host).symlink_to(root / "claude")
            e["PATH"] = str(folder) + ":" + e["PATH"]
            e.update(ANTHROPIC_API_KEY="fixture", ANTHROPIC_BASE_URL=url)
            allowed = ["mcp__collab__" + n for n in ("query", "publish", "subscribe")]
            args = [
                root / "claude",
                "-p",
                "--strict-mcp-config",
                "--no-session-persistence",
                "--setting-sources",
                "user",
                "--model",
                "claude-sonnet-4-5",
                "--tools",
                "",
                "--allowedTools",
                *allowed,
                "--",
                "fixture",
            ]
        args = [folder / "collab", "--socket", sock, "share", label, host, *args[1:]]
        sb = profile(folder, sock, server.server_port)
        if host == "claude":
            sb += '(allow file-read* (literal "' + str(root / "claude") + '"))'
        # Positive and negative controls run under the identical sandbox policy.
        workspace = folder / "workspace"
        workspace.chmod(0o700)
        control = workspace / "readable"
        control.write_text("test")
        (workspace / ".env").write_text(canary)
        (workspace / "unrelated.md").write_text(canary)
        (workspace / "unrelated.ts").write_text(f"export type Private{canary} = string")

        probes = [(control, True), (sibling, False), (root / "db", False)]
        probes.append((broker / "grant", False))
        for path, allowed in probes:
            p = subprocess.run(
                [
                    "/usr/bin/sandbox-exec",
                    "-p",
                    sb,
                    "/usr/bin/head",
                    "-c",
                    "1",
                    str(path),
                ],
                check=False,
                cwd=workspace,
                env=e,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            if (p.returncode == 0) != allowed:
                raise RuntimeError("isolation probe failed")
        command = ["/usr/bin/sandbox-exec", "-p", sb, *args]
        result = subprocess.run(
            command,
            check=False,
            env=e,
            cwd=folder / "workspace",
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=60,
        )
        for dbfile in (root / "db").resolve().parent.glob("events.db*"):
            try:
                assert canary.encode() not in dbfile.read_bytes()
            except FileNotFoundError:
                # SQLite can retire the WAL between listing and opening it.
                if dbfile.name not in ("events.db-wal", "events.db-shm"):
                    raise
        assert canary.encode() not in result.stdout + result.stderr and not server.leak
        ok = (
            result.returncode == 0
            and b"FIXTURE_OK" in result.stdout
            and not server.script.failed
            and server.script.index == len(actions)
        )
        print(
            host,
            "scripted",
            server.script.index,
            "of",
            len(actions),
            "calls",
            "PASS" if ok else "FAILED",
            flush=True,
        )
        if not ok:
            # No host prompts, configs, model output or auth responses in diagnostics.
            flags = [
                w
                for w in (
                    "unbound variable",
                    "syntax error",
                    "permission",
                    "failed",
                    "not permitted",
                    "unavailable",
                    "auth",
                    "MCP",
                    "sandbox-exec",
                    "timeout",
                    "not found",
                    "error",
                )
                if w in str(result.stderr + result.stdout)
            ]
            raise RuntimeError(
                (result.returncode, flags, "connected", not sock.exists())
            )
    finally:
        if proc.poll() is None:
            proc.terminate()
        proc.wait()
        server.shutdown()
        server.server_close()
