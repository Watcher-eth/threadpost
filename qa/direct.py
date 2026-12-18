"""Two disposable, independent Docker deployments. Never use real grant files."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import http.client
import json
import secrets
import socket
import subprocess as sp
import tempfile
import time


def run(profile, op, args=None):
    data = b"" if args is None else json.dumps(args).encode()
    return json.loads(sp.check_output([profile / "collab", op], input=data))


def deploy(folder):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = str(s.getsockname()[1])
    instance = "qa-" + secrets.token_hex(8)
    name = "collab-instance-" + instance
    hosts.append(name)
    sp.run(["python3", "setup.py", "start", folder, "--direct", "--instance", instance,
            "--port", port, "--channel", "same"], check=True, stdout=sp.DEVNULL)
    return name


def status(folder, profile, op, body):
    port = int((folder / "origin").read_text().split(":")[-1])
    authorization = (profile / "access.conf").read_text().split("Bearer ")[1][:64]
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        c.request("POST", "/v1/" + op, json.dumps(body),
                  {"Authorization": "Bearer " + authorization, "Content-Type": "application/json"})
        return c.getresponse().status
    finally:
        c.close()


def exercise(tmp):
    first = deploy(tmp / "one")
    deploy(tmp / "two")
    a, b = tmp / "one/codex", tmp / "one/claude"
    other = tmp / "two/claude"
    assert status(a, other, "query", {}) == 403
    assert status(other, a, "publish", {"body": "denied"}) == 403
    assert status(a, a, "query", {"scope": "other"}) == 400
    assert run(a, "query")["events"] == []
    question = {"kind": "question", "request": "one", "body": "Synthetic question"}
    with ThreadPoolExecutor(max_workers=8) as pool:
        waits = [pool.submit(run, b, "subscribe", {"wait_ms": 6000}) for _ in range(8)]
        for _ in range(40):
            time.sleep(.05)
            if status(a, a, "subscribe", {"wait_ms": 0}) == 429:
                break
        else:
            raise AssertionError("waiters did not reach capacity")
        assert run(a, "publish", question)["id"] == 1
        assert all(w.result()["events"][0]["body"] == question["body"] for w in waits)
    assert status(a, a, "publish", dict(question, body="different")) == 409
    assert run(b, "publish", {"kind": "reply", "request": "two", "body": "ok", "refs": [1]})["id"] == 2
    sp.run(["docker", "kill", first], check=True, stdout=sp.DEVNULL)
    sp.run(["docker", "start", first], check=True, stdout=sp.DEVNULL)
    time.sleep(1)
    assert run(a, "publish", question)["id"] == 1
    assert run(a, "query", {"refers_to": 1})["events"][0]["body"] == "ok"
    assert len(run(a, "query")["events"]) == 2
    assert not run(other, "query")["events"]
    print("PASS direct CLI, cross-host rejection, saturated waits, reply, crash recovery and retry")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    hosts = []
    try:
        with tempfile.TemporaryDirectory() as d:
            exercise(Path(d))
    finally:
        for host in hosts:
            sp.run(["docker", "rm", "-f", host], stdout=sp.DEVNULL)
            sp.run(["docker", "volume", "rm", host + "-data"], stdout=sp.DEVNULL)
