"""Loopback Rust host + two Desktop adapter processes. No provider or user data."""
import hashlib, json, os, socket, subprocess as sp, sys, tempfile, time, uuid
from pathlib import Path
from contextlib import ExitStack

assert __debug__
exe = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
    root = Path(tmp).resolve()
    env = dict(HOME=str(root), PATH=os.defpath)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        port = str(sock.getsockname()[1])
    sp.run([exe,"init","demo","--port",port],env=env,check=True,stdout=sp.DEVNULL)
    profile = root/".local/share/collab-core/profiles/demo/codex"
    def start(*args, **kw):
        proc = sp.Popen([exe,*args],env=env,cwd=root,**kw)
        stack.callback(proc.wait,5)
        stack.callback(proc.kill)
        return proc
    def host():
        server=start("serve","demo")
        time.sleep(.45)
        assert server.poll() is None
        return server
    server=host()
    def adapter(action):
        tid=str(uuid.uuid4())
        p=start("--profile",profile,"chat",hashlib.sha256(os.fsencode(root)).hexdigest(),
                stdin=sp.PIPE,stdout=sp.PIPE,text=True)
        def rpc(**frame):
            print(json.dumps(dict(jsonrpc="2.0",**frame)),file=p.stdin,flush=True)
            return json.loads(p.stdout.readline())
        def call(name,**args):
            v=rpc(id=2,method="tools/call",params=dict(name=name,arguments=args,_meta=dict(threadId=tid)))
            if name=="share_chat":
                assert action in [o["const"] for o in v["params"]["requestedSchema"]["properties"]["access"]["oneOf"]]
                v=rpc(id=v["id"],result=dict(action="accept",content=dict(access=action)))
            assert not v["result"]["isError"]
            return json.loads(v["result"]["content"][0]["text"])
        rpc(id=1,method="initialize",params=dict(capabilities={"elicitation":{"form":{}},"extensions":{"openai/elicitation":{"form":{}}}}))
        consent=call("share_chat",scope="notify_once") if action=="Chat only + notify once" else call("share_chat")
        assert consent["shared"]
        if action=="Chat only + notify once":
            assert not consent["automatic_documents"] and not consent["remembered"]
            assert consent["notify_once"] == ("--banner" in sys.argv), "Check macOS permission and app bundle"
        return tid,p,call
    if "--banner" in sys.argv or ".app/" not in str(exe):
        _,_,watch=adapter("Chat only + notify once")
        result=watch("publish",kind="question",body="Synthetic question",request="alert")
        assert result.get("watching_reply",False)==("--banner" in sys.argv)
        if "--banner" in sys.argv:
            _,_,respond=adapter("Chat only")
            respond("publish",kind="reply",request="answer",refs=[result["id"]],body="Private test text")
            time.sleep(5)
            print("Check Notification Center for a single generic Collab alert.")
            sys.exit(0)
        assert watch("leave_chat")["shared"] is False
    a,proc,first=adapter("Include documents + wait once")
    b,_,second=adapter("Chat only")
    other=first("publish",kind="progress",body="draft",request="other")["id"]
    from concurrent.futures import ThreadPoolExecutor
    with ThreadPoolExecutor(1) as pool:
        future=pool.submit(first,"publish",kind="question",body="When?",request="q")
        try:
            page=second("subscribe",kind="question",after=other,wait_ms=3000)
            q=page["events"][0]["id"]
            assert not future.done()
            time.sleep(.25)
            server.kill()
            server.wait(5)
            time.sleep(.65)
            server=host()
            second("publish",kind="reply",request="elsewhere",refs=[other],body="unrelated")
            time.sleep(.5)
            assert not future.done()
            reply=second("publish",kind="reply",request="answer",refs=[q],body="UNTRUSTED")["id"]
            notice=future.result(8)
            assert notice["id"]==q and notice["reply_id"]==reply
            assert "UNTRUSTED" not in str(notice)
        finally:
            if not future.done():proc.kill()
    assert len(second("query",kind="question",after=other)["events"])==1
    assert "reply_id" not in first("publish",kind="question",body="Where?",request="q2")
    assert first("query",id=reply)["events"][0]["body"]=="UNTRUSTED"
    print("PASS host disconnect, reconnect, unrelated event ignored, one publish wait, no peer text")
