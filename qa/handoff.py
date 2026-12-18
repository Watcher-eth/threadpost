"""macOS disposable synthetic two-CLI integration test. No production model endpoint."""

import argparse
import hashlib
import json
import secrets
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from scripted import start_server

CONTRACT = Path(__file__).with_name("contract-v8.json").read_text()
DIGEST = hashlib.sha256(CONTRACT.encode()).hexdigest()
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


def invoke(host, actions, root, scope, *, local=None, broker=None):
    canary = secrets.token_hex(20)
    sibling = root / "private-sibling"
    sibling.write_text(canary)
    folder = Path(tempfile.mkdtemp(dir=root))
    if local:
        actions = actions(folder / "workspace")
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
        [BIN, "broker", broker, sock]
        if broker
        else [BIN, "listen", root / "db", scope, host, sock],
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
        bridge = ["-i", "/usr/bin/nc", "-U", str(sock)]
        if broker:
            shutil.copyfile(BIN, folder / "collab")
            (folder / "collab").chmod(0o700)
            (folder / host).symlink_to(
                shutil.which("codex") if host == "codex" else root / "claude"
            )
            e["PATH"] = str(folder) + ":" + e["PATH"]
        if host == "codex":
            backend = (
                "" if broker else 'command="/usr/bin/env"\nargs=' + json.dumps(bridge)
            )
            (home / ".codex/config.toml").write_text(f'''model="gpt-5.4"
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
{backend}
''')
            args = [
                shutil.which("codex"),
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox",
                # macOS cannot nest Seatbelt. Only this offline model fixture
                # runs edits under the external sandbox verified below.
                "danger-full-access" if local else "read-only",
                "fixture",
            ]
        else:
            e.update(ANTHROPIC_API_KEY="fixture", ANTHROPIC_BASE_URL=url)
            config = json.dumps(
                {"mcpServers": {"collab": {"command": "/usr/bin/env", "args": bridge}}}
            )
            allowed = ["mcp__collab__" + n for n in ("query", "publish", "subscribe")]
            if local:
                allowed += ["Write", "Edit"]
            args = [
                root / "claude",
                "-p",
                "--strict-mcp-config",
                *([] if broker else ["--mcp-config", config]),
                "--no-session-persistence",
                "--setting-sources",
                "user",
                "--model",
                "claude-sonnet-4-5",
                "--tools",
                "Write,Edit" if local else "",
                "--allowedTools",
                *allowed,
                "--",
                "fixture",
            ]
        if broker:
            args = [folder / "collab", "--socket", sock, "agent", host, *args[1:]]
        sb = profile(folder, sock, server.server_port)
        if host == "claude":
            sb += '(allow file-read* (literal "' + str(root / "claude") + '"))'
        # Positive and negative controls run under the identical sandbox policy.
        workspace = folder / "workspace"
        workspace.chmod(0o700)
        control = workspace / "readable"
        control.write_text("test")
        probes = [(control, True), (sibling, False), (root / "db", False)]
        if broker:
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
        if local:
            # Exercise the outer sandbox's write boundary before any model action.
            for target, permitted in [
                (workspace / "allowed", True),
                (root / "outside", False),
            ]:
                probe = subprocess.run(
                    ["/usr/bin/sandbox-exec", "-p", sb, "/usr/bin/touch", target],
                    env=e,
                    cwd=workspace,
                    capture_output=True,
                )
                if (probe.returncode == 0) != permitted:
                    raise RuntimeError("write isolation probe failed")
        command = ["/usr/bin/sandbox-exec", "-p", sb, *args]
        if local:
            (workspace / "contracts").mkdir()
            command = [
                BIN,
                "--profile",
                local,
                "local",
                "entitlements",
                "--share",
                "contracts",
                "--",
                *command,
            ]
        result = subprocess.run(
            command,
            check=False,
            env=e,
            cwd=folder / "workspace",
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=100 if local else 45,
        )
        for dbfile in root.glob("db*"):
            assert canary.encode() not in dbfile.read_bytes()
        assert canary.encode() not in result.stdout + result.stderr and not server.leak
        ok = (
            (not local or b"question #3" in result.stderr)
            and result.returncode == 0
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


def direction(root, asker, responder):
    scope = asker + "-asks"

    def control(actor, cmd, *args, body=None):
        data = json.dumps(body).encode() if body is not None else b""
        out = subprocess.run(
            [BIN, cmd, root / "db", scope, actor, *args],
            input=data,
            env=ENV,
            cwd=root,
            capture_output=True,
            check=True,
        )
        return json.loads(out.stdout or b"null")

    for actor, role in [
        (asker, "writer"),
        (responder, "writer"),
        ("runner", "source"),
        ("review", "reader"),
    ]:
        control(actor, "grant", role)

    def pub(actor, **args):
        return control(actor, "call", "publish", body=args)

    pub(
        responder,
        request="seed",
        kind="message",
        body="Owner: API team. Paywall uses v7.",
    )
    q = {
        "request": "ask",
        "kind": "question",
        "body": "Can expiresAt be null? Need current contract and both checks.",
    }
    invoke(asker, [("query", {}, "Paywall"), ("publish", q, "committed")], root, scope)
    assert (
        control("review", "call", "query", body={"kind": "question"})["events"][0][
            "author"
        ]
        == asker
    )
    for request, status, rev in [
        ("check-a", "fail", 8),
        ("check-b", "pass", 8),
        ("old", "pass", 7),
    ]:
        pub("runner", request=request, kind="check", body=status, revision=rev)
    pub("runner", request="contract", kind="artifact", body=CONTRACT, revision=8)
    reply = {
        "kind": "reply",
        "request": "answer",
        "body": "Null only for lifetime. Revision 8 failed then passed.",
        "refs": [2, 3, 4, 6],
        "revision": 8,
    }
    invoke(
        responder,
        [("subscribe", {"after": 1}, DIGEST), ("publish", reply, "committed")],
        root,
        scope,
    )
    assert pub(responder, **reply)["id"] == 7
    invoke(
        asker,
        [
            ("subscribe", {"after": 2, "refers_to": 2}, "lifetime"),
            ("query", {"id": 6}, DIGEST),
            ("query", {"kind": "check"}, "fail"),
        ],
        root,
        scope,
    )
    rows = control("review", "call", "query", body={})["events"]
    assert (
        len(rows) == 7
        and rows[6]["author"] == responder
        and rows[6]["refs"] == [2, 3, 4, 6]
    )
    assert [r["body"] for r in rows if r["kind"] == "check" and r["revision"] == 8] == [
        "fail",
        "pass",
    ]
    assert hashlib.sha256(rows[5]["body"].encode()).hexdigest() == DIGEST
    print(scope, "verified one logical reply, checks and digest", flush=True)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    a = argparse.ArgumentParser()
    a.add_argument("binary", type=Path)
    BIN = a.parse_args().binary.resolve()
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        root = Path(tmp)
        shutil.copyfile(shutil.which("claude"), root / "claude")
        (root / "claude").chmod(0o700)
        direction(root, "codex", "claude")
        direction(root, "claude", "codex")
