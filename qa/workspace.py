"""Loopback project policy, file replacement, two hosts, routing and revocation."""

import json, os, secrets, socket, subprocess as sp, sys, tempfile, time
from pathlib import Path

assert __debug__
exe = Path(sys.argv[1]).resolve()

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    marker = "Marker" + secrets.token_hex(14)
    env = dict(HOME=tmp, PATH="/usr/bin:/bin", SECRET=marker)
    base = root / ".local/share/collab-core"
    author = base / "profiles/a/codex"
    peer = base / "profiles/a/claude"
    unrelated = base / "profiles/b/claude"
    hosts = []

    def cli(*args, body=None, ok=True):
        data = json.dumps(body).encode() if body is not None else b""
        r = sp.run(
            [exe, *args], input=data, env=env, cwd=root, capture_output=True, timeout=8
        )
        assert (r.returncode == 0) == ok and marker.encode() not in r.stdout + r.stderr
        return r.stdout

    def read(who=peer, op="query", body=None):
        return json.loads(cli("--profile", who, op, body=body or {}))["events"]

    def wait(n):
        for _ in range(60):
            rows = read()
            if len(rows) >= n:
                return rows
            time.sleep(0.06)
        raise AssertionError((n, len(rows)))

    try:
        for host in ("a", "b"):
            with socket.socket() as test:
                test.bind(("127.0.0.1", 0))
                port = str(test.getsockname()[1])
            cli("init", host, "--port", port, "--channel", "same")
            hosts.append(sp.Popen([exe, "serve", host], env=env, cwd=root))
        time.sleep(0.4)
        src = root / "packages" / "contracts"
        src.mkdir(parents=True)
        other = root / "outside"
        other.mkdir()
        bad = f"export interface {marker} {{ bad: string; }}"
        for f in [
            other / "original.ts",
            src / ".hidden.ts",
            src / "credentials.ts",
            src / "file.test.ts",
            src / ".env",
            src / "other.txt",
        ]:
            f.write_text(bad)
        (src / "alias.ts").symlink_to(other / "original.ts")
        (src / "linked.ts").hardlink_to(other / "original.ts")
        (src / "link").symlink_to(other)
        (root / "alias").symlink_to(root / "packages")
        os.mkfifo(src / "blocked.ts")
        prefix = ["--profile", author, "local", "export", "--share"]
        for unsafe in (
            ".",
            "../outside",
            "alias/contracts",
            "packages/../outside",
            "packages/contracts/link",
        ):
            cli(*prefix, unsafe, "--", "/usr/bin/true", ok=False)
        doc = src / (marker + ".ts")
        doc.write_text(f'''// {marker}
const internal="{marker}";
const example = `export interface {marker} {{ hidden: string; }}`;
export type Inputs={{ enabled?: boolean; values: number[]; mode: "{marker}" }};
export function apply(input: Inputs, count: number=1): boolean {{ console.log("{marker}"); return true; }}
''')
        with sp.Popen(
            [exe, *prefix, "packages/contracts", "--", "/bin/sh", "-c", "read -r end"],
            env=env,
            cwd=root,
            stdin=sp.PIPE,
            stderr=sp.PIPE,
        ) as runner:
            try:
                first = wait(2)
                assert len(first) == 2 and len(read(peer, "threads")) == 1
                assert not read(unrelated, "threads") and not read(unrelated, "inbox")
                shape = json.loads(first[1]["body"])["artifact"]["exports"]
                assert shape["apply"]["parameters"]["input"]["type"] == {
                    "ref": "Inputs"
                }
                assert shape["Inputs"]["type"]["mode"]["type"] == "unknown"
                doc.write_text(doc.read_text().replace("return true", "return false"))
                time.sleep(1)
                assert read() == first
                (src / "v2").mkdir()
                addition = src / "v2/new.ts"
                addition.write_text("export interface Added { amount: number; }")
                assert "Added" in wait(3)[2]["body"]
                addition.unlink()
                assert json.loads(wait(4)[3]["body"])["state"] == "unavailable"
                cli(
                    "--profile",
                    peer,
                    "publish",
                    body=dict(
                        kind="change",
                        key=first[0]["key"],
                        expected=4,
                        request="spoof",
                        body="no",
                    ),
                    ok=False,
                )
                cli(
                    "--profile",
                    peer,
                    "publish",
                    body=dict(kind="question", request="q", refs=[2], body="contract?"),
                )
                cli(
                    "--profile",
                    peer,
                    "publish",
                    body=dict(kind="question", request="other", body="general"),
                )
                assert [e["id"] for e in read(author, "inbox")] == [5] and not read(
                    peer, "inbox"
                )
                assert read(author, "query", {"view": "notices"}) == [
                    {"id": 5, "kind": "question"}
                ]
                assert not read(unrelated, "query", {"view": "notices"})
                cli("revoke", "a", first[0]["author"])
                addition.write_text("export type Revoked = { value: number }")
                time.sleep(1.2)
            finally:
                _, err = runner.communicate(b"end\n", timeout=6)
        assert (
            runner.returncode and b"question #5" in err and marker.encode() not in err
        )
        assert len(read()) == 6
        # A renamed root cannot turn an already approved path into a new grant.
        empty = root / "scope"
        empty.mkdir()
        with sp.Popen(
            [
                exe,
                "--profile",
                peer,
                "local",
                "swap",
                "--share",
                "scope",
                "--",
                "/bin/sh",
                "-c",
                "read -r end",
            ],
            env=env,
            cwd=root,
            stdin=sp.PIPE,
            stderr=sp.PIPE,
        ) as runner:
            try:
                wait(7)
                empty.rename(root / "moved")
                empty.mkdir()
                (empty / "public.ts").write_text(bad)
                (root / "moved" / "public.ts").write_text(bad)
                time.sleep(0.9)
            finally:
                _, err = runner.communicate(b"end\n", timeout=6)
        assert runner.returncode and b"sharing interrupted" in err and len(read()) == 7
        assert all(
            marker.encode() not in f.read_bytes()
            for f in (base / "hosts/a").glob("events.db*")
        )
        print(
            "PASS folder scope, canaries, links, literal exclusion, new files, deletion, spoof denial, targeted delivery, isolation and revoke"
        )
    finally:
        for host in hosts:
            host.terminate()
            host.wait()
