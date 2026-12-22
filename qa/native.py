"""Black-box conformance. All grants, processes and state are disposable."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess as sp
import sys
import tempfile
import time

assert __debug__
binary = Path(sys.argv[1]).resolve()

def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return str(s.getsockname()[1])

def run(*args, body=b"", ok=True, exe=None):
    if isinstance(body, dict):
        body = json.dumps(body).encode()
    p = sp.run([exe or binary, *args], input=body, capture_output=True, env=env, timeout=12)
    assert (p.returncode == 0) == ok, (args, p.returncode, p.stderr[:200])
    return p.stdout

def launch(*args):
    p=sp.Popen([binary,*args],env=env,stdin=sp.DEVNULL)
    procs.append(p)
    for _ in range(150):
        assert p.poll() is None
        if args[0]=='broker':
            if Path(args[2]).is_socket(): break
        else:
            info=Path(env['HOME'])/'.local/share/collab-core/hosts'/args[1]/'host.json'
            try:
                with socket.create_connection(('127.0.0.1',json.loads(info.read_text())['port']),.1): break
            except OSError: pass
        time.sleep(.02)
    else: raise AssertionError("service failed to become ready")
    return p

def call(profile,op="query",body=None,*args):
    return json.loads(run(op,*args,body=body or {},exe=profile/"collab"))

def exercise(d):
    pa,pb,pc=port(),port(),port()
    for name,p in [('a',pa),('b',pb)]:
        run("init",name,"--port",p,"--channel","same")
    host=launch("serve","a")
    launch("serve","b")
    run("serve","a",ok=False)
    base=d/".local/share/collab-core"
    a=base/"profiles/a/codex"
    b=base/"profiles/a/claude"
    c=base/"profiles/b/codex"
    grant=(a/"grant").read_text()
    assert grant not in str(run('list','a'))
    run("init","a",ok=False)
    assert call(a)["events"]==[]
    with ThreadPoolExecutor(max_workers=10) as pool:
        futures=[pool.submit(call,b,"subscribe",{"wait_ms":5000}) for _ in range(8)]
        for _ in range(50):
            for f in futures:
                if f.done():
                    raise AssertionError(("wait ended early",f.exception()))
            time.sleep(.05)
            rs=sp.run([b/"collab","subscribe"],input=b'{"wait_ms":10}',env=env,capture_output=True,timeout=4)
            if rs.returncode!=0:
                assert b"busy" in rs.stderr,rs.stderr[:120]
                break
        else: raise AssertionError("no saturation response")
        q={"kind":"question","request":"first","body":"synthetic"}
        assert call(a,"publish",q)["id"]==1
        assert all(f.result()["events"][0]["body"]=="synthetic" for f in futures)
    reply=dict(kind="reply",request="second",body="yes",refs=[1])
    assert call(b,"publish",reply)["id"]==2
    assert not call(c)["events"]
    (d/"bad").mkdir(mode=0o700)
    shutil.copy(a/"grant",d/"bad/grant")
    shutil.copy(c/"origin",d/"bad/origin")
    run('--profile',d/'bad','query',ok=False)
    run("invite","a","review","reader")
    invite=next((base/"hosts/a").glob("invite-*")).read_bytes()
    origin="http://127.0.0.1:"+pa
    run("join",d/"peer","--origin",origin,"--channel","wrong",body=invite,ok=False)
    run("join",d/"review","--origin",origin,"--channel","same",body=invite)
    run("join",d/"duplicate","--origin",origin,"--channel","same",body=invite,ok=False)
    run("publish",body=q,exe=d/"review/collab",ok=False)
    assert len(call(d/"review")["events"])==2
    actor=next(m["actor"] for m in json.loads(run("list","a")) if m["name"]=="review")
    run("revoke","a",actor)
    run("query",exe=d/"review/collab",ok=False)
    mark=["--checkpoint","inbox"]
    assert call(a,"subscribe",{"limit":1},*mark)["cursor"]==1
    host.kill();host.wait()
    launch("serve","a")
    assert call(a,"publish",q)["id"]==1
    # The author was offline when the answer arrived. Discovery needs no body.
    assert call(a,"query",{"view":"notices"})["events"] == [{"kind":"reply","id":2}]
    header, = call(a,"subscribe",{"view":"index","refers_to":1,"after":1,"wait_ms":500})["events"]
    assert "body" not in header and header["id"] == 2
    assert call(a,"query",{"id":header["id"]})["events"][0]["body"] == "yes"
    assert call(a,"subscribe",{"limit":1},*mark)["cursor"]==1
    run("ack","inbox","2",exe=a/"collab",ok=False)
    run("ack","inbox","1",exe=a/"collab")
    assert call(a,"query",{},*mark)["events"][0]["id"]==2
    run("query",*mark,body={"kind":"reply"},exe=a/"collab",ok=False)
    run("backup","a",d/"snapshot")
    run("backup","a",d/"snapshot",ok=False)
    run("restore","restored",d/"snapshot","--port",pc)
    launch("serve","restored")
    (d/"bad/origin").write_text("http://127.0.0.1:"+pc)
    assert json.loads(run("--profile",d/"bad","query",body={"refers_to":1}))["events"][0]["id"]==2
    assert json.loads(run("--profile",d/"bad","publish",body=q))["id"]==1
    (d/"review/origin").write_text("http://127.0.0.1:"+pc)
    run("query",exe=d/"review/collab",ok=False)
    sock=d/"bus"
    launch("broker",b,sock)
    with socket.socket(socket.AF_UNIX) as session:
        session.settimeout(3)
        session.connect(str(sock))
        session.sendall(b'{"op":"query","body":{}}\n')
        assert json.loads(session.makefile('rb').readline())['ok']['cursor']==2
    assert json.loads(run("--socket",sock,"query"))["cursor"]==2
    run("--socket",sock,"list",ok=False)
    if sys.platform=="darwin":
        isolated=d/"isolated"
        isolated.mkdir()
        tool=isolated/"collab"
        # Keep the signed app intact. Copying just its executable can cause
        # macOS to kill the process before any sandbox rule is exercised.
        if binary.parts[-3:]==("Contents","MacOS","Collab") and binary.parents[2].suffix==".app":
            shutil.copytree(binary.parents[2],isolated/"Collab.app")
            tool=isolated/"Collab.app/Contents/MacOS/Collab"
        else:
            shutil.copy(binary,tool)
        policy=f'''(version 1)(allow default)(deny file-read* (subpath "{d}"))
        (allow file-read* (subpath "{isolated}") (literal "{sock}"))
        (deny file-write*)(deny network*)
        (allow network-outbound (remote unix-socket (path "{sock}")))'''
        def sandbox(*args):
            return sp.run(["/usr/bin/sandbox-exec","-p",policy,tool,*args],env=env,capture_output=True,input=b"{}",cwd=isolated)
        assert sandbox("--profile",a,"query").returncode!=0
        assert sandbox("list","a").returncode!=0
        assert json.loads(sandbox("--socket",sock,"query").stdout)["cursor"]==2
    print("PASS native grants, crash, contention, checkpoints, restore, replay, scoped broker, isolation")

with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
    d=Path(tmp).resolve()
    env={"PATH":"/no-programs","HOME":str(d)}
    procs=[]
    try:exercise(d)
    finally:
        for p in procs:
            if p.poll() is None:p.terminate()
            p.wait()
