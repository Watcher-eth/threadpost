"""End-to-end OpenSSH test. Requires Docker and an unused loopback port 2222."""

import json
import os
import subprocess as sp
import tempfile
import time
from pathlib import Path


def run(*args, ok=True, **opts):
    r = sp.run(args, capture_output=True, text=True, timeout=20, **opts)
    if (r.returncode == 0) != ok:
        raise RuntimeError(
            f"{args[0]} unexpected exit {r.returncode}: {r.stderr[:250]}"
        )
    return r.stdout.strip()


def exercise(cid, root):
    def admin(*args, **opts):
        return run("docker", "exec", cid, "core", *args, **opts)

    time.sleep(1)
    host = admin("key")

    def join(name, role):
        env = dict(os.environ, HOME=str(root / name))
        data = run("sh", "join.sh", "127.0.0.1", host, env=env).splitlines()
        cfg = json.loads(data[-1])["mcpServers"]["collab"]
        cmd = [cfg["command"], *cfg["args"]]
        run(*cmd, input="", ok=False)
        admin("invite", name, role, data[1])
        admin("invite", name + "2", role, data[1], ok=False)
        return cmd

    def request(method="tools/list", **params):
        return (
            json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)) + "\n"
        )

    def call(cmd, name, **kwargs):
        data = request("tools/call", name=name, arguments=kwargs)
        return json.loads(run(*cmd, input=data))["result"]

    a = join("alice", "writer")
    b = join("bob", "reader")
    admin("invite", "bad;name", "writer", host, ok=False)
    admin("invite", "guest", "writer", "invalid", ok=False)
    # Even a client specifying an arbitrary SSH command gets only MCP.
    tools = json.loads(run(*a, "echo unexpected", input=request()))["result"]["tools"]
    assert {t["name"] for t in tools} == {"publish", "subscribe", "query"}
    assert not call(a, "publish", request="one", kind="question", body="synthetic")[
        "isError"
    ]
    assert call(b, "publish", request="two", kind="message", body="forbidden")[
        "isError"
    ]
    run("docker", "restart", cid)
    time.sleep(1)
    assert admin("key") == host
    assert (
        "synthetic" in call(b, "subscribe", after=0, wait_ms=100)["content"][0]["text"]
    )
    with sp.Popen(b, stdin=sp.PIPE, stdout=sp.PIPE, text=True) as p:
        p.stdin.write(request())
        p.stdin.flush()
        assert "publish" in p.stdout.readline()
        admin("revoke", "bob")
        out, _ = p.communicate(
            request("tools/call", name="query", arguments={}), timeout=8
        )
        assert json.loads(out)["result"]["isError"]
    run(*b, input=request(), ok=False)
    assert "synthetic" in call(a, "query")["content"][0]["text"]
    print(
        "PASS: join, forced MCP, read/write roles, restart, active and future revocation"
    )


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    with tempfile.TemporaryDirectory() as tmp:
        cid = run("docker", "run", "-d", "-p", "127.0.0.1:2222:2222", "collab-qa:local")
        try:
            exercise(cid, Path(tmp))
        finally:
            run("docker", "rm", "-fv", cid)
