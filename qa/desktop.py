"""Check desktop tool discovery and reconnects against a disposable local channel."""

import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess as sp
import sys
import tempfile
import time

assert __debug__
binary = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    env = {"HOME": tmp, "PATH": os.defpath}
    with socket.socket() as test:
        test.bind(("127.0.0.1", 0))
        port = str(test.getsockname()[1])
    sp.run(
        [binary, "init", "demo", "--port", port], env=env, check=True, stdout=sp.DEVNULL
    )
    profiles = root / ".local/share/collab-core/profiles/demo"
    server = sp.Popen([binary, "serve", "demo"], env=env)

    def session(actor, calls, *, label=None, hint=None):
        requests = [("initialize", {}), ("tools/list", {})] + [
            ("tools/call", dict(name=name, arguments=args)) for name, args in calls
        ]
        data = "".join(
            json.dumps(dict(jsonrpc="2.0", method=method, params=params, id=i)) + "\n"
            for i, (method, params) in enumerate(requests)
        )
        out = sp.check_output(
            [binary, "--profile", profiles / actor, "desktop", label or actor],
            input=data,
            env=env,
            text=True,
            timeout=10,
        )
        results = [json.loads(line)["result"] for line in out.splitlines()]
        assert len(results) == len(requests)
        assert [t["name"] for t in results[1]["tools"]] == [
            "query",
            "subscribe",
            "publish",
        ]
        if hint:
            assert hint in results[1]["tools"][0]["description"]
        assert not any(r.get("isError") for r in results)
        return [json.loads(r["content"][0]["text"]) for r in results[2:]]

    try:
        time.sleep(0.5)
        session("claude", [])
        (first,) = session(
            "codex", [("publish", dict(kind="question", request="q", body="When?"))]
        )
        assert first["id"] == 1
        found, reply = session(
            "claude",
            [
                ("query", dict(view="index")),
                ("publish", dict(kind="reply", request="r", body="Noon", refs=[1])),
            ],
        )
        assert (
            found["events"][0]["key"].startswith("thread.codex.") and reply["id"] == 2
        )
        (inbox,) = session("codex", [("query", dict(view="inbox"))])
        assert inbox["events"][0]["body"] == "Noon"
        assert session("codex", [("query", dict(view="inbox"))])[0]["events"] == []
        replay = session("codex", [("query", dict(view="inbox", after=0))])[0]
        assert replay["events"] == inbox["events"]
        retry = ("publish", dict(kind="question", request="q", body="When?"))
        assert session("codex", [retry])[0] == first
        # A channel question is discoverable before the first peer post.
        session("claude", [], hint="question #1")
        session("claude", [("query", dict(view="index"))], hint="question #1")
        second = session("codex", [("publish", dict(kind="question", request="next", body="Where?"))])[0]
        session("claude", [("query", dict(id=second["id"]))])
        server.terminate()
        server.wait()
        server = sp.Popen([binary, "serve", "demo"], env=env)
        time.sleep(0.5)
        read = [("query", dict(view="inbox", limit=1))]
        assert session("claude", read, hint="question #1")[0]["events"][0]["id"] == 1
        assert session("claude", read)[0]["events"][0]["id"] == second["id"]
        assert session("claude", read)[0]["events"] == []
        assert session("claude", read, label="different")[0]["events"][0]["id"] == 1
        print("PASS retries, broadcast, replay, filtered gaps, independent cursors and restart")

        approved = root / "Planning"
        approved.mkdir()
        fingerprint = hashlib.sha256(os.fsencode(approved.resolve())).hexdigest()
        cmd = [binary, "--profile", profiles / "codex", "workspace", "team", fingerprint]
        def index():
            return session("claude", [("query", dict(view="index", limit=32))])[0]["events"]
        before = len(index())
        assert sp.run(cmd, cwd=root, env=env, input=b"", capture_output=True).returncode
        sp.run([*cmd[:3], "tools", *cmd[4:]], cwd=approved, env=env, input=b"", check=True)
        assert len(index()) == before
        for _ in range(2):
            sp.run(cmd, cwd=approved, env=env, input=b"", check=True)
        session("claude", [])
        changes = index()[before:]
        assert len(changes) == 4 and len({row["key"] for row in changes}) == 1
        assert [row["version"] for row in changes] == [1,2,3,4]
        assert all(row["kind"] == "activity" for row in changes)
        assert "Planning" not in json.dumps(changes)
        print("PASS opt-in workspace announcements, copied config refusal and silent tools")
    finally:
        server.terminate()
        server.wait()
