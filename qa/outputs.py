"""Automatic artifact exchange across two processes with synthetic private controls."""
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess as sp
import sys
import tempfile
import time

assert __debug__
binary = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp).resolve()
    work = home / "work"
    work.mkdir()
    out = work / "Collab Outputs"
    marker = os.urandom(24).hex()
    env = dict(HOME=str(home), PATH=os.defpath, PRIVATE_MARKER=marker)
    with socket.socket() as test:
        test.bind(("127.0.0.1", 0))
        port = str(test.getsockname()[1])

    def cli(*args, body=None):
        return sp.check_output([binary, *args], env=env, cwd=work, input=json.dumps(body).encode(), timeout=12)

    cli("init", "demo", "--port", port)
    root = home / ".local/share/collab-core"
    profiles = root / "profiles/demo"
    db = root / "hosts/demo/events.db"
    server = sp.Popen([binary, "serve", "demo"], env=env)
    cmd = [binary, "--profile", profiles / "codex", "outputs", "team",
           hashlib.sha256(os.fsencode(work)).hexdigest()]

    def read(**args):
        return json.loads(cli("--profile", profiles/"claude", "query", body=args))

    def start():
        proc = sp.Popen(cmd, cwd=work, stdin=sp.PIPE, env=env, stdout=sp.PIPE)
        proc.stdin.write(b'{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n')
        proc.stdin.flush()
        assert proc.stdout.readline()
        return proc

    def stop():
        writer.communicate(timeout=6)
        assert writer.returncode == 0

    writer = None
    try:
        time.sleep(.5)
        outside = work / "unrelated.md"
        outside.write_text(marker)
        out.symlink_to(work)
        assert sp.run(cmd, cwd=work, env=env, input=b"", capture_output=True).returncode
        out.unlink()
        writer = start()
        assert read(view="threads")["events"][0]["online"]
        assert read(view="context")["active"] == [1]
        (out/"link.md").symlink_to(outside)
        os.link(outside,out/"copy.md")
        (out/"sub").mkdir()
        (out/"sub/notes.md").write_text(marker)
        for name in (".env",".hidden.md","secrets.txt","backup.env.txt","key.pem"):
            (out/name).write_text(marker)
        (out/"large.txt").write_text(marker*2000)
        (out/"binary.txt").write_bytes(b"\0"+marker.encode())
        os.mkfifo(out/"pipe.txt")
        text = "café "*4000
        (out/"summary.md").write_text(text)
        page = json.loads(cli("--profile",profiles/"claude","subscribe",body=dict(kind="artifact",wait_ms=5000)))
        event, = page["events"]
        assert event["file_name"]=="summary.md" and "body" not in event
        assert event["size"]==len(text.encode())
        assert event["sha256"]==hashlib.sha256(text.encode()).hexdigest()
        assert read(view="context")["updates"]==[[event["id"],"artifact"]]
        assert read(id=event["id"])["events"][0]["body"]==text
        (out/"summary.md").write_text("revision")
        (out/"second.md").write_text(text)
        stop()
        assert not read(view="context")["active"]
        assert len(read(kind="artifact")["events"])==3
        assert read(id=event["id"])["events"][0]["body"]==text
        (out/"offline.md").write_text(marker)
        writer = start()
        stop()
        assert len(read(kind="artifact")["events"])==3
        with sqlite3.connect(db) as con:
            assert con.execute("SELECT count(*) FROM blob").fetchone()==(2,)
        assert all(marker.encode() not in f.read_bytes() for f in db.parent.glob("events.db*"))
        print("PASS opt-in, on-demand retrieval, revisions, deduplication, offline baseline and private controls")
    finally:
        if writer and writer.poll() is None:
            writer.kill()
            writer.wait()
        server.terminate()
        server.wait()
