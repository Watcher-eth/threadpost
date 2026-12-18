"""Private localhost-only HTTP test. Never log invitation or member credentials."""

from concurrent.futures import ThreadPoolExecutor
import http.client
import json
import subprocess as sp
import sys
import tempfile
import time
from pathlib import Path

ORIGIN = "http://127.0.0.1:8787"
DB = "/data/log/events.db"


def request(path, token, body, origin=ORIGIN):
    client = http.client.HTTPConnection("127.0.0.1", 8787, timeout=6)
    try:
        client.request(
            "POST",
            "/" + path,
            json.dumps(body),
            {
                "Authorization": "Bearer " + token,
                "Origin": origin,
                "Content-Type": "application/json",
            },
        )
        response = client.getresponse()
        return response.status, json.loads(response.read() or "null")
    finally:
        client.close()


def exercise(cid):
    def owner():
        out = sp.check_output(
            ["docker", "exec", cid, "collab", "portal", DB, "admin", ORIGIN], text=True
        )
        return out.strip().split("#admin=")[1]

    admin = owner()
    assert request("list", admin, {}, "https://wrong.invalid")[0] == 403
    assert (
        request("invite", admin, dict(name="X", role="source", scopes=["a"]))[0] == 400
    )

    def invite(name, role):
        return request(
            "invite", admin, dict(name=name, role=role, scopes=["api", "design"])
        )[1]["code"]

    writer = invite("alice", "writer")
    reader = invite("bob", "reader")
    for _ in range(2):
        assert request("offer", reader, {})[1]["role"] == "reader"
    for bad in [[], ["admin"], ["api", "api"], ["design", "admin"]]:
        assert request("join", reader, bad)[0] == 403
    assert request("list", reader, {})[0] == 403
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(lambda _: request("join", reader, ["api"]), range(2)))
    assert sorted(status for status, _ in results) == [200, 403]
    creds = next(v for status, v in results if status == 200)
    assert list(creds) == ["api"]
    bob = creds["api"]
    assert request("offer", reader, {})[0] == 403
    alice = request("join", writer, ["api", "design"])[1]
    assert alice["api"] != alice["design"]

    def tool(token, name, **args):
        return request(
            "mcp",
            token,
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": name, "arguments": args},
            },
        )

    question = {"kind": "question", "request": "one", "body": "Synthetic event"}
    assert tool(bob, "publish", **question)[1]["result"]["isError"]
    assert not tool(alice["api"], "publish", **question)[1]["result"]["isError"]
    assert request("invite", bob, {})[0] == 403
    assert tool(admin, "query")[0] == 403
    sp.run(["docker", "restart", cid], check=True, stdout=sp.DEVNULL)
    time.sleep(1)
    assert "Synthetic event" in str(tool(bob, "query"))
    assert "Synthetic event" not in str(tool(alice["design"], "query"))
    # The headless helper must consume only the chosen scope and keep keys private.
    with tempfile.TemporaryDirectory() as tmp:
        link = ORIGIN + "/#join=" + invite("peer", "reader")
        profile = Path(tmp) / "peer"
        args = [sys.argv[1], "join", "--origin", ORIGIN, str(profile), "--channel", "api",
                "--mcp", "claude"]
        run = sp.run(args, input=link, text=True, capture_output=True, check=True)
        config = profile / "claude.json"
        assert config.stat().st_mode & 0o077 == 0
        server = json.loads(config.read_text())["mcpServers"]["collab"]
        key = server["headers"]["Authorization"].split()[1]
        assert key not in run.stdout + run.stderr and link not in run.stdout + run.stderr
        assert "Synthetic event" in str(tool(key, "query"))
        assert tool(key, "publish", **question)[1]["result"]["isError"]
        assert request("offer", link.split("=")[1], {})[0] == 403
    blocked = invite("eve", "reader")
    people = request("list", admin, {})[1]
    ids = {p["name"]: p["actor"] for p in people}
    assert request("revoke", admin, ids["eve"])[0] == 200
    assert request("join", blocked, ["api"])[0] == 403
    with ThreadPoolExecutor(max_workers=1) as pool:
        waiting = pool.submit(tool, bob, "subscribe", after=1, wait_ms=4000)
        time.sleep(0.35)
        assert request("revoke", admin, ids["bob"])[0] == 200
        assert waiting.result(timeout=2)[1]["result"]["isError"]
    assert tool(bob, "query")[0] == 403
    assert tool(alice["api"], "query")[0] == 200
    assert request("list", owner(), {})[0] == 200
    assert request("list", admin, {})[0] == 403
    print(
        "PASS: preview, concurrent single use, subset, roles, isolation, restart, cancel, revoke, owner rotation"
    )


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    cid = sp.check_output(
        [
            "docker",
            "run",
            "-d",
            "--pull=never",
            "--user",
            "10001:10001",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "-p",
            "127.0.0.1:8787:8787",
            "-e",
            "COLLAB_CONTAINER=1",
            "collab-portal-qa:local",
            "collab",
            "portal",
            DB,
            "serve",
            ORIGIN,
        ],
        text=True,
    ).strip()
    try:
        time.sleep(1)
        exercise(cid)
    finally:
        sp.run(["docker", "rm", "-fv", cid], check=True, stdout=sp.DEVNULL)
