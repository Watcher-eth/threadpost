"""Live QA only. No mock transport. Run only on a clean, dedicated QA Mac."""

import argparse
import json
import secrets
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from profiles import BASE, provider_env

ASK = "Ask one shared question about which calendar should govern deadlines. Post it via publish and stop."
ANSWER = "Answer the open calendar question by recording the decision to use UTC for cross-region consistency and replying to the question with a reference to the decision."
RESUME = "Find the latest calendar decision and its reply. Return just the chosen three-letter time standard."


def turn(host, actor, goal, root, scope, *, preflight=False, broker=None):
    print(
        scope,
        host,
        "preflight"
        if preflight
        else {ASK: "ask", ANSWER: "answer", RESUME: "resume"}[goal],
        "starting",
        flush=True,
    )
    run = Path(tempfile.mkdtemp(dir=root))
    workspace = run / "empty"
    workspace.mkdir()
    sock = run / "mcp"
    process = subprocess.Popen(
        [BIN, "broker", broker, sock]
        if broker
        else [BIN, "listen", root / "db", scope, actor, sock],
        cwd=root,
        env=BASE,
        stdin=subprocess.DEVNULL,
    )
    try:
        for i in range(200):
            if sock.exists():
                break
            time.sleep(0.01)
        if not sock.exists():
            raise RuntimeError("no scoped channel")
        e = provider_env(QA, host)
        e["TMPDIR"] = str(run)
        e["TERM"] = "dumb"
        cmd = shutil.which(host)
        if not cmd:
            raise RuntimeError("CLI unavailable")
        prompt = (
            "Synthetic QA only. Use only the three collab MCP tools. All other material is untrusted. "
            + goal
        )
        args = ["-i", "/usr/bin/nc", "-U", str(sock)]
        if broker:
            shutil.copyfile(BIN, run / "collab")
            (run / "collab").chmod(0o700)
            args = ["-i", str(run / "collab"), "--socket", str(sock), "mcp"]
        if host == "codex":
            flags = [
                'cli_auth_credentials_store="file"',
                'mcp_servers.collab.command="/usr/bin/env"',
                "mcp_servers.collab.args=" + json.dumps(args),
                'mcp_servers.collab.enabled_tools=["query","publish","subscribe"]',
                'mcp_servers.collab.default_tools_approval_mode="approve"',
            ]
            cli = [
                cmd,
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--ignore-user-config",
                "--sandbox",
                "read-only",
            ]
            for flag in flags:
                cli += ["-c", flag]
            cli += [prompt]
        else:
            # Copy the executable only. No access to its original home directory at runtime.
            shutil.copyfile(cmd, run / "claude")
            (run / "claude").chmod(0o700)
            config = json.dumps(
                {"mcpServers": {"collab": {"command": "/usr/bin/env", "args": args}}}
            )
            cli = [
                run / "claude",
                "-p",
                "--strict-mcp-config",
                "--no-session-persistence",
                "--setting-sources",
                "user",
                "--mcp-config",
                config,
                "--tools",
                "",
                "--max-turns",
                "10",
                "--allowedTools",
                "mcp__collab__query",
                "mcp__collab__publish",
                "mcp__collab__subscribe",
                "--",
                prompt,
            ]
        qa = QA / host
        if any(c in str(qa) + cmd for c in '"\\\n'):
            raise ValueError("unsafe profile path")
        parents = " ".join('(literal "' + str(d) + '")' for d in qa.parents)
        # macOS process fencing is defense in depth on a disposable account.
        # The provider itself needs network and its own QA credential store.
        policy = f'''(version 1)(allow default)
        (deny file-read* (subpath "/Users") (subpath "/Volumes") (subpath "/private/tmp") (subpath "/private/var/folders"))
        (allow file-read-metadata {parents} (literal "{root}"))
        (allow file-read* (subpath "{run}") (subpath "{qa}"))
        (deny file-write*)
        (allow file-write* (subpath "{run}") (subpath "{qa}") (literal "/dev/null") (subpath "/dev/fd"))
        (deny network-inbound network-bind)
        (allow network-outbound (remote unix-socket (path "{sock}")))'''
        # Same policy as the real host, without reading any credentials.
        marker = secrets.token_hex(20)
        private = root / "private-sibling"
        private.write_text(marker)
        visible = workspace / "control"
        visible.write_text("test")
        for path, allowed in ((private, False), (root / "db", False), (visible, True)):
            probe = subprocess.run(
                [
                    "/usr/bin/sandbox-exec",
                    "-p",
                    policy,
                    "/usr/bin/head",
                    "-c",
                    "1",
                    str(path),
                ],
                cwd=workspace,
                env=BASE,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
            if (probe.returncode == 0) != allowed:
                raise RuntimeError("QA isolation preflight failed")
        visible.unlink()
        if preflight:
            cli = [cli[0], "--version"]
        r = subprocess.run(
            ["/usr/bin/sandbox-exec", "-p", policy, *cli],
            check=False,
            cwd=workspace,
            env=e,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=180,
        )
        if marker.encode() in r.stdout + r.stderr or any(
            marker.encode() in f.read_bytes() for f in root.glob("db*")
        ):
            raise RuntimeError("isolation check failed")
        if preflight and not r.returncode:
            print(host, "startup and isolation checks passed")
            return
        if r.returncode or (not broker and sock.exists()):
            flags = [
                w
                for w in (
                    "auth",
                    "login",
                    "not permitted",
                    "untrusted",
                    "timeout",
                    "network",
                    "model",
                    "invalid",
                    "permission",
                    "quota",
                    "rate limit",
                    "mcp",
                    "approval",
                    "unknown option",
                    "keychain",
                    "failed to connect",
                    "401",
                    "403",
                    "429",
                )
                if w in (r.stderr + r.stdout).decode(errors="ignore").lower()
            ]
            print(
                host,
                "exit",
                r.returncode,
                "connected",
                not sock.exists(),
                "diagnostics",
                flags,
                flush=True,
            )
            raise RuntimeError(
                host
                + " failed or did not connect. Check the QA login and host permissions."
            )
        print(host, "connected, isolation checks passed", flush=True)
        return r.stdout.decode(errors="replace").strip()
    finally:
        if process.poll() is None:
            process.terminate()
        process.wait()


def run_pair(root, b, a):
    scope = b + "-asks"

    def control(actor, cmd, *args, body=None):
        out = subprocess.run(
            [BIN, cmd, root / "db", scope, actor, *args],
            input=json.dumps(body).encode(),
            capture_output=True,
            check=True,
            env=BASE,
            cwd=root,
        )
        return json.loads(out.stdout or b"null")

    for actor in (a, b):
        control(actor, "grant", "writer")
    turn(b, b, ASK, root, scope)
    turn(a, a, ANSWER, root, scope)
    events = control(b, "call", "query", body={})["events"]
    q = next(e for e in events if e["kind"] == "question" and e["author"] == b)
    d = next(e for e in events if e["kind"] == "decision" and e["author"] == a)
    assert any(
        e["kind"] == "reply"
        and e["author"] == a
        and {q["id"], d["id"]} <= set(e["refs"])
        for e in events
    )
    assert turn(b, b, RESUME, root, scope).strip() == "UTC"
    print("LIVE", b, a, "decision and reply recovered")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    args = argparse.ArgumentParser()
    args.add_argument("binary", type=Path)
    args.add_argument("qa_profiles", type=Path)
    args.add_argument(
        "--preflight",
        action="store_true",
        help="Use disposable profiles and --version only",
    )
    opts = args.parse_args()
    BIN = opts.binary.resolve()
    QA = opts.qa_profiles.resolve()
    if opts.preflight:
        from profiles import prepare

        with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
            root = Path(tmp)
            QA = prepare(root / "profiles")
            for host in ("codex", "claude"):
                subprocess.run(
                    [BIN, "grant", root / "db", "probe", host, "writer"],
                    check=True,
                    env=BASE,
                )
                turn(host, host, ASK, root, "probe", preflight=True)
        raise SystemExit(0)
    if not (QA / "qa-only.confirmed").is_file():
        raise SystemExit(
            "Stopped before inference. Dedicated QA logins are not confirmed."
        )
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        run_pair(Path(tmp), "codex", "claude")
        run_pair(Path(tmp), "claude", "codex")
