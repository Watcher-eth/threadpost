"""Experimental macOS shared-answer path. Local models, no account, no MCP."""

import json, secrets, shutil, socket, subprocess as sp, sys, tempfile, time
from pathlib import Path
from handoff import ENV
from scripted import start_server

assert __debug__
binary = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
    root = Path(tmp)
    canary = secrets.token_hex(18)
    env = dict(ENV, HOME=tmp, PRIVATE_VALUE=canary)
    for name in (".env", "CLAUDE.md", "AGENTS.md", "private.txt"):
        (root / name).write_text(canary)

    def cli(*args, body=None):
        return sp.check_output(
            [binary, *args],
            cwd=root,
            env=env,
            input=json.dumps(body).encode(),
            timeout=10,
        )

    with socket.socket() as test:
        test.bind(("127.0.0.1", 0))
        cli("init", "demo", "--port", str(test.getsockname()[1]))
    host = sp.Popen([binary, "serve", "demo"], cwd=root, env=env)
    server = start_server([], canary)
    server.private_root = tmp.encode()
    try:
        time.sleep(0.35)

        def profile(agent):
            return root / ".local/share/collab-core/profiles/demo" / agent

        # Actively try to open synthetic private inputs under the same policy.
        box = root / "probe"
        box.mkdir()
        (box / "ok").write_text("ok")
        (box / "link").symlink_to(root / ".env")
        policy = (
            (Path(__file__).parent.parent / "src/turn.sb")
            .read_text()
            .replace("{port}", str(server.server_port))
        )
        for path in [
            box / "ok",
            box / "link",
            root / ".env",
            root / "private.txt",
            profile("claude") / "grant",
        ]:
            assert path.exists()
            probe = sp.run(
                [
                    "/usr/bin/sandbox-exec",
                    "-D",
                    "CLI=/bin/cat",
                    "-D",
                    f"ROOT={box}",
                    "-p",
                    policy,
                    "/bin/cat",
                    path,
                ],
                env=ENV,
                cwd=box,
                stdout=sp.DEVNULL,
                stderr=sp.DEVNULL,
            )
            assert (probe.returncode == 0) == (path == box / "ok")
        print("PASS sandbox controls, private file, symlink, env file and grant denied")

        def ask(agent, ref, expected, answer, ok=True):
            server.brief, server.answer, server.seen = expected, answer, False
            result = sp.run(
                [
                    binary,
                    "--profile",
                    profile(agent),
                    "answer",
                    str(ref),
                    agent,
                    shutil.which(agent),
                    str(server.server_port),
                ],
                cwd=root,
                env=env,
                stdin=sp.DEVNULL,
                capture_output=True,
                timeout=35,
            )
            assert (
                not server.leak and canary.encode() not in result.stdout + result.stderr
            )
            if (result.returncode == 0) != ok or not server.seen:
                print(
                    agent,
                    result.returncode,
                    "brief received",
                    server.seen,
                    "no publication",
                )
                raise AssertionError
            print(agent, "PASS", "automatic answer" if ok else "oversize refused")
            if ok:
                return json.loads(result.stdout)["id"]

        brief = "Which calendar should we use for deadlines?"
        cli(
            "--profile",
            profile("claude"),
            "publish",
            body=dict(kind="question", request="q", body=brief),
        )
        a = "Use UTC because all regions need the same cutoff."
        b = "Draft: SELECT CURRENT_TIMESTAMP AT TIME ZONE 'UTC';"
        assert ask("codex", 1, brief, a) == 2
        assert ask("claude", 2, a, b) == 3
        assert ask("codex", 3, b, "UTC draft reviewed.") == 4
        for agent in ("claude", "codex"):
            ask(agent, 1, brief, "x" * 9000, False)
        events = json.loads(cli("--profile", profile("codex"), "query", body={}))[
            "events"
        ]
        assert len(events) == 4 and [e["refs"] for e in events[1:]] == [[1], [2], [3]]
        assert [e["body"].strip() for e in events[1:]] == [a, b, "UTC draft reviewed."]
        assert canary not in json.dumps(events) and not server.leak
        print("PASS linked answers in both directions, canaries absent")
    finally:
        server.shutdown()
        server.server_close()
        host.terminate()
        host.wait()
