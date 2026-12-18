"""Concurrent Claude Code and Codex draft exchange in both directions. Scripted models."""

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
import threading

import handoff

assert __debug__
binary = handoff.BIN = Path(sys.argv[1]).resolve()
v1 = "export interface Entitlement { active: boolean; expiresAt: string; }"
v2 = v1.replace("string;", "string | null;")


def author(workspace):
    path = str(workspace / "contracts" / "Entitlement.ts")
    return [
        ("Write", {"file_path": path, "content": v1}, "Entitlement.ts"),
        ("subscribe", {"after": 2, "wait_ms": 30000, "view": "inbox"}, "question #3"),
        ("query", {"id": 3}, "lifetime"),
        (
            "Edit",
            {
                "file_path": path,
                "old_string": "string;",
                "new_string": "string | null;",
            },
            "Entitlement.ts",
        ),
        ("subscribe", {"kind": "change", "after": 3, "wait_ms": 10000}, "union"),
        (
            "publish",
            {
                "kind": "reply",
                "body": "Null means lifetime",
                "request": "answer",
                "refs": [3, 4],
            },
            "committed",
        ),
    ]


def codex_author(workspace):
    actions = author(workspace)
    for i, contract in [(0, v1), (3, v2)]:
        actions[i] = (
            "exec_command",
            {
                "cmd": f"echo '{contract}' > contracts/Entitlement.ts && echo EDITED",
                "login": False,
            },
            "EDITED",
        )
    return actions


def consumer(root, host, sent):
    def wait_for_reply():
        sent.set()
        return {"kind": "reply", "wait_ms": 20000}

    handoff.invoke(
        host,
        [
            ("query", {"view": "threads"}, "thread.entitlements"),
            ("query", {"id": 2}, "Entitlement"),
            (
                "publish",
                {
                    "kind": "question",
                    "body": "Can lifetime access omit expiration?",
                    "refs": [2],
                    "request": "ask",
                },
                "committed",
            ),
            ("subscribe", wait_for_reply, "Null means lifetime"),
            ("query", {"id": 4}, "union"),
        ],
        root,
        "demo",
        broker=root / ".local/share/collab-core/profiles/demo" / host,
    )


def run(root, consume=None, producer="claude"):
    env = dict(handoff.ENV, HOME=str(root))

    def cli(*args, body=None):
        data = json.dumps(body).encode() if body else b""
        return sp.check_output(
            [binary, *args], input=data, env=env, cwd=root, timeout=12
        )

    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = str(sock.getsockname()[1])
    cli("init", "demo", "--port", port)
    store = root / ".local/share/collab-core"
    (root / "db").symlink_to(store / "hosts/demo/events.db")
    profile = store / "profiles/demo" / producer

    def events():
        return json.loads(cli("--profile", profile, "query", body={"after": 0}))[
            "events"
        ]

    service = sp.Popen([binary, "serve", "demo"], cwd=root, env=env)
    try:
        time.sleep(0.4)
        shutil.copyfile(shutil.which("claude"), root / "claude")
        (root / "claude").chmod(0o700)
        sent = threading.Event()

        def edit(workspace):
            actions = (author if producer == "claude" else codex_author)(workspace)
            if not consume:
                # The double pauses for concurrent work, then checks only its OWN draft.
                # The question ID must arrive automatically alongside that result.
                def check_own_draft():
                    assert sent.wait(30)
                    return {"id": 2}

                actions[1] = ("query", check_own_draft, "question #3")
            return actions

        with concurrent.futures.ThreadPoolExecutor(1) as pool:
            writer = pool.submit(
                handoff.invoke,
                producer,
                edit,
                root,
                "demo",
                local=profile,
                broker=profile,
            )
            for _ in range(120):
                if writer.done():
                    writer.result()
                if any(json.loads(r["body"])["state"] == "draft" for r in events()):
                    break
                time.sleep(0.1)
            assert len(events()) == 2 and not writer.done(), (
                "draft missing before agent exit"
            )
            if consume:
                consume(root)
            else:
                consumer(root, "codex" if producer == "claude" else "claude", sent)
            writer.result()
        rows = events()
        assert [r["kind"] for r in rows] == [
            "change",
            "change",
            "question",
            "change",
            "reply",
            "change",
        ]
        thread = [r for r in rows if r["kind"] == "change"]
        assert len({r["key"] for r in thread}) == 1
        assert [r["version"] for r in thread] == [1, 2, 3, 4]
        assert [r["refs"] for r in thread] == [[], [1], [2], [4]]
        assert rows[4]["refs"] == [3, 4] and rows[2]["refs"] == [2]
        assert all(
            r["author"] == rows[0]["author"] for r in rows if r["kind"] != "question"
        )
        assert rows[2]["author"] != rows[0]["author"]
        docs = [json.loads(r["body"]) for r in thread]
        assert [d["state"] for d in docs] == ["started", "draft", "draft", "ended"]
        shapes = [
            d["artifact"]["exports"]["Entitlement"]["interface"]["expiresAt"]["type"]
            for d in docs[1:3]
        ]
        assert shapes == ["string", {"union": ["string", "null"]}], shapes
        assert docs[1]["artifact"]["resource"] == docs[2]["artifact"]["resource"]
        assert [
            v["id"] for v in json.loads(cli("--profile", profile, "inbox"))["events"]
        ] == [3]
        assert [
            v["id"] for v in json.loads(cli("--profile", profile, "threads"))["events"]
        ] == [6]
        assert all(
            hashlib.sha256(r["body"].encode()).hexdigest() == r["sha256"]
            for r in thread
        )
        assert not list(root.rglob(".git"))
        assert (
            next(root.glob("*/workspace/contracts/Entitlement.ts")).read_text().strip()
            == v2
        )
        print(
            "PASS pre-commit edit, discovery, question, revised draft, linked answer, replay"
        )
    finally:
        service.terminate()
        service.wait()


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[2] == "--live-codex":
        import live

        live.QA = Path(sys.argv[3]).resolve()
        if not (live.QA / "qa-only.confirmed").is_file():
            raise SystemExit("Dedicated QA profile confirmation required")
        live.BIN = binary
        live.ASK = (
            "You are implementing a paywall. Discover the current draft. Ask exactly one "
            "question about lifetime access and expiration, including the lowercase word lifetime "
            "and referencing the draft event ID. Wait for the reply using subscribe with kind "
            "reply and wait_ms 20000. Inspect the revised draft. Return only the TypeScript "
            "definition of a paywall input that uses the revised expiresAt type, with the branch "
            "condition for detecting lifetime access. Do not send more than one message."
        )

        def ask(root):
            text = live.turn(
                "codex",
                "codex",
                live.ASK,
                root,
                "demo",
                broker=root / ".local/share/collab-core/profiles/demo/codex",
            )
            assert all(term in text for term in ("expiresAt", "string", "null", "=="))

        with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
            run(Path(tmp), ask)
        raise SystemExit(0)
    assert len(sys.argv) == 2
    for host in ("codex", "claude"):
        with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
            run(Path(tmp), producer=host)
