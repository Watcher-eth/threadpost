"""Language-independent shared threads with real CLIs and deterministic local models."""

import concurrent.futures
import hashlib
import json
from pathlib import Path
import shutil
import socket
import subprocess as sp
import sys
import tempfile
import time
import handoff

assert __debug__
binary = handoff.BIN = Path(sys.argv[1]).resolve()


def send(kind, body, refs=()):
    return (
        "publish",
        dict(kind=kind, body=body, refs=list(refs), request=kind),
        "committed",
    )


def exchange(root, writer, reader):
    env = dict(handoff.ENV, HOME=str(root))

    def cli(*args, body=None):
        data = json.dumps(body).encode() if body is not None else b""
        return sp.check_output(
            [binary, *args], input=data, env=env, cwd=root, timeout=12
        )

    with socket.socket() as test:
        test.bind(("127.0.0.1", 0))
        port = str(test.getsockname()[1])
    cli("init", "demo", "--port", port)
    store = root / ".local/share/collab-core"
    (root / "db").symlink_to(store / "hosts/demo/events.db")

    def profile(host):
        return store / "profiles/demo" / host

    def events():
        return json.loads(
            cli("--profile", profile(reader), "query", body={"limit": 32})
        )["events"]

    server = sp.Popen([binary, "serve", "demo"], cwd=root, env=env)
    try:
        time.sleep(0.4)
        shutil.copyfile(shutil.which("claude"), root / "claude")
        (root / "claude").chmod(0o700)
        draft = (
            "SELECT date_trunc('day', started_at AT TIME ZONE 'UTC') FROM tasks;"
            if writer == "codex"
            else "# Launch plan\nUse UTC for calendar boundaries."
        )
        author = [
            send("progress", "Reconciling deadlines across regions"),
            send("decision", "Choose UTC so all clients agree on calendar days."),
            send("artifact", draft, [3]),
            (
                "subscribe",
                {"view": "inbox", "after": 4, "wait_ms": 30000},
                "Which calendar applies?",
            ),
            send("reply", "Use calendar days in UTC.", [7, 3, 4]),
        ]
        peer = [
            ("query", {"view": "threads"}, "thread.calendar"),
            ("query", {"view": "index", "kind": "artifact"}, "artifact"),
            ("query", {"id": 4}, "UTC"),
            send("question", "Which calendar applies?", [4]),
            (
                "subscribe",
                {"view": "inbox", "after": 7, "wait_ms": 20000},
                "Use calendar days",
            ),
            ("query", {"id": 3}, "Choose UTC"),
        ]
        with concurrent.futures.ThreadPoolExecutor(1) as pool:
            task = pool.submit(
                handoff.invoke,
                writer,
                author,
                root,
                "demo",
                label="calendar",
                broker=profile(writer),
            )
            for _ in range(150):
                if task.done():
                    task.result()
                if len(events()) >= 4:
                    break
                time.sleep(0.1)
            assert len(events()) == 4 and not task.done()
            handoff.invoke(
                reader, peer, root, "demo", label="planning", broker=profile(reader)
            )
            task.result()
        rows = events()
        assert (
            rows[3]["body"] == draft
            and rows[3]["sha256"] == hashlib.sha256(draft.encode()).hexdigest()
        )
        assert rows[5]["body"] == "received" and rows[5]["refs"] == [4]
        assert rows[7]["body"] == "received" and rows[7]["refs"] == [7]
        assert rows[8]["kind"] == "reply" and rows[8]["refs"] == [7, 3, 4]
        for host in (writer, reader):
            heads = json.loads(cli("--profile", profile(host), "threads"))["events"]
            assert len(heads) == 2 and all(r["state"] == "ended" for r in heads)
            for head in heads:
                trace = [r for r in rows if r["key"] == head["key"]]
                assert [r["version"] for r in trace] == list(range(1, len(trace) + 1))
                assert all(r["author"] == head["author"] for r in trace)
            inbox = json.loads(cli("--profile", profile(host), "inbox"))["events"]
            assert [r["kind"] for r in inbox] == [
                "question" if host == writer else "reply"
            ]
        assert not list(root.rglob(".git"))
        print(
            "PASS",
            writer,
            reader,
            "active threads, progress, decision, artifact, read receipts, linked response and offline replay",
        )
    finally:
        server.terminate()
        server.wait()


if __name__ == "__main__":
    for pair in [("codex", "claude"), ("claude", "codex")]:
        with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
            exchange(Path(tmp), *pair)
