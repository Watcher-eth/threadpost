"""Check desktop tool discovery and reconnects against a disposable local channel."""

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

    def session(actor, calls):
        requests = [("initialize", {}), ("tools/list", {})] + [
            ("tools/call", dict(name=name, arguments=args)) for name, args in calls
        ]
        data = "".join(
            json.dumps(dict(jsonrpc="2.0", method=method, params=params, id=i)) + "\n"
            for i, (method, params) in enumerate(requests)
        )
        out = sp.check_output(
            [binary, "--profile", profiles / actor, "desktop", actor],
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
        print("PASS silent discovery, project routing and reconnect")
    finally:
        server.terminate()
        server.wait()
