"""One real stdio adapter, interleaved chat IDs, recording loopback host."""
import time, hashlib, http.server, json, os, socket, subprocess as sp, sys, tempfile, threading, uuid
from pathlib import Path
assert __debug__
exe = Path(sys.argv[1]).resolve()
calls = []
committed = {}
release_receipt = threading.Event()
class Host(http.server.BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def do_POST(self):
        calls.append((self.path,json.loads(self.rfile.read(int(self.headers['content-length'])))))
        path,body=calls[-1]
        if path=="/join":
            assert body==["workshop"] and self.headers["Authorization"]=="Bearer "+"c"*64
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps({"workshop":"a"*64}).encode())
            return
        if body.get('body')=='DENIED\n':
            self.send_error(403)
            return
        if body.get("body")=="RECOVER\n" and calls.count((path,body))==1:
            self.send_error(503)
            return
        if body.get('body')=='OFFLINE\n':
            self.send_error(503)
            return
        self.send_response(200)
        self.end_headers()
        if path=="/v1/publish":
            existing=next((k for k,v in committed.items() if v.get("request")==body.get("request")),None)
            if existing and body.get('body')=='LOST_RECEIPT\n':
                assert committed[existing]==dict(body,id=existing)
                self.wfile.write(json.dumps(dict(id=existing,state="committed")).encode())
                return
            n=len(committed)+1
            committed[n]=dict(body,id=n)
            if body.get("body")=="LOST_RECEIPT\n":
                return  # committed, then disconnected without a receipt
            if body.get("body")=="SLOW_RECEIPT\n":
                release_receipt.wait(3)
            result=dict(id=n,state="committed")
        elif path=="/v1/subscribe" and body.get("wait_ms")==25000:
            result=dict(events=[dict(kind=body.get("kind","question"),id=17,key="peer",body="PRIVATE_PEER")])
        elif body.get("id") in committed:
            result=dict(events=[committed[body["id"]]])
        else:
            result=dict(cursor=7,events=[dict(kind="question",id=7,key="peer",body="PRIVATE_PEER")])
        self.wfile.write(json.dumps(result).encode())
host=http.server.ThreadingHTTPServer(('127.0.0.1',0),Host)
threading.Thread(target=host.serve_forever,daemon=True).start()
a,b=str(uuid.uuid4()),str(uuid.uuid4())
with tempfile.TemporaryDirectory() as t:
    p=Path(t).resolve()
    env=dict(HOME=str(p),PATH=os.defpath)
    def cli(*args):return [exe,'--profile',p,*args]
    for name,value in [('origin','http://127.0.0.1:'+str(host.server_port)),('grant','a'*64)]:
        (p/name).write_text(value)
        (p/name).chmod(0o600)
    inline="--inline" in sys.argv
    if inline:
        (p/"inline-documents").write_bytes((p/"origin").read_bytes())
        (p/"inline-documents").chmod(0o600)
    def rpc(method,params):
        stream.write(json.dumps(dict(id=1,jsonrpc='2.0',method=method,params=params)).encode()+b'\n')
        stream.flush()
        return json.loads(reader.readline())['result']
    def call(id,name,args):
        return rpc('tools/call',dict(name=name,arguments=args,_meta={'threadId':id}))
    def status(expected):
        for _ in range(150):
            r=json.loads(call(a,"delivery_status",{})["content"][0]["text"])
            if r["delivery"]==expected:return r
            time.sleep(.02)
        raise AssertionError((expected,r))
    def probe():
        for op in ('initialize','tools/list'):
            assert 'PRIVATE_PEER' not in str(rpc(op,{}))
        for tid in (b,None,'','invalid'):
            for op in ('publish','query','subscribe'):
                r=call(tid,op,{'view':'inbox','threadId':a})
                assert r['isError'] and 'PRIVATE_PEER' not in str(r)
            assert call(tid,'query',{})['isError']
            assert call(tid,'publish',dict(request='bad',kind='message',body='CANARY'))['isError']
            call(tid,'observe',dict(session=a,batch='one'))
    folder=hashlib.sha256(os.fsencode(p)).hexdigest()
    with sp.Popen(cli('chat',folder),env=env,cwd=p,stdin=sp.PIPE,stdout=sp.PIPE) as proc:
        stream,reader=proc.stdin,proc.stdout
        probe()
        assert call(a,'query',{})['isError']
        listed = {t["name"]: t["inputSchema"] for t in rpc("tools/list",{})["tools"]}
        assert listed["share_documents"]==dict(type="object",properties={},additionalProperties=False)
        assert call(a,"share_documents",{"scope":"chat"})["isError"]
        assert listed["share_chat"]["properties"]["scope"]["enum"] == ["documents_only","notify_once"]
        assert call(a,"share_chat",{})["isError"]
        if sys.platform=="darwin":
            rpc("initialize",{"capabilities":{"elicitation":{"form":{}}}})
            def send(**frame):
                stream.write(json.dumps(dict(jsonrpc="2.0",**frame)).encode()+b'\n')
                stream.flush()
            def ask(name="share_chat",method="elicitation/create",**args):
                send(id=17,method="tools/call",params=dict(name=name,arguments=args,_meta=dict(threadId=a)))
                req=json.loads(reader.readline())
                assert req["method"]==method
                assert req["params"].get("mode")== (None if method=="openai/form" else "form")
                if args.get("scope")=="notify_once":
                    choices=req["params"]["requestedSchema"]["properties"]["access"]["oneOf"]
                    assert [c["const"] for c in choices]==["Keep private","Chat only + notify once"]
                if name=="share_documents":
                    assert ("receive the text inline" in req["params"]["message"])==inline
                    schema=req["params"]["requestedSchema"]
                    assert schema["required"]==["documents"]
                    field=schema["properties"]["documents"]
                    assert field["type"]=="string"
                    choices=["Keep private","Share documents only"]
                    if method=="openai/elicitation/create":
                        assert schema["x-openai-accept-options-property"]=="documents"
                        assert field["oneOf"]==[dict(title=c,const=c) for c in choices+["Remember: Share documents only"]]
                    else:
                        assert "x-openai-accept-options-property" not in schema
                        assert field["default"]=="Keep private" and field["enum"]==choices
                return req["id"]
            yes=dict(action="accept",content={"access":"Include documents"})
            rid=ask()
            send(id="wrong",result=yes)
            assert call(b,"query",{})["isError"]
            send(method="notifications/cancelled",params={"requestId":17})
            send(id=rid,result=yes)
            assert call(a,"query",{})["isError"]
            send(id=ask(),result=dict(action="decline"))
            assert json.loads(reader.readline())["result"]["isError"]
            send(id=ask(),result=yes)
            reply=json.loads(reader.readline())
            consent=json.loads(reply["result"]["content"][0]["text"])
            assert reply["id"]==17 and consent["documents_authorized"]
            assert consent["automatic_documents"] is None and "hooks" in consent["warning"]
            assert call(b,"query",{})["isError"]
            assert not call(a,"leave_chat",{})["isError"]
            assert [b.get("presence") for _,b in calls]==[True,False]
            calls.clear()
            assert call(a,"query",{})["isError"]
            send(id=ask(scope="documents_only"),result=yes)
            assert json.loads(reader.readline())["result"]["isError"]
            send(id=ask("share_documents"),result=yes)
            assert json.loads(reader.readline())["result"]["isError"]
            for bad in ({}, {"documents":"Keep private"}, {"documents":True}, {"documents":"true"}, {"documents":"Share documents only","access":"Chat only"}):
                send(id=ask("share_documents"),result=dict(action="accept",content=bad))
                assert json.loads(reader.readline())["result"]["isError"]
            for ext,method in [({"openai/form":{}},"openai/form"), ({"openai/elicitation":{"form":{}}},"openai/elicitation/create")]:
                rpc("initialize",{"capabilities":{"elicitation":{"form":{}},"extensions":ext}})
                send(id=ask("share_documents",method),result={"action":"decline"})
                assert json.loads(reader.readline())["result"]["isError"]
                assert call(a,"query",{})["isError"]
            for bad in ({}, {"documents":"Keep private"}, {"documents":True}):
                send(id=ask("share_documents",method),result=dict(action="accept",content=bad))
                assert json.loads(reader.readline())["result"]["isError"]
            send(id=ask("share_documents",method),result=dict(action="accept",content={"documents":"Share documents only"}))
            result=json.loads(reader.readline())["result"]
            assert not result["isError"] and json.loads(result["content"][0]["text"])["documents_only"]
            for op in ("query","subscribe","publish"):
                assert call(a,op,dict(request="x",kind="message",body="no") if op=="publish" else {})["isError"]
            assert call(b,"query",{})["isError"]
            assert not call(a,"leave_chat",{})["isError"]
            inbox=p/"document-approvals"
            inbox.mkdir(mode=0o700)
            rid=ask("share_documents",method)
            pending,=inbox.iterdir()
            # A different file cannot authorize this request.
            fake=pending.with_suffix(".approved")
            fake.touch(mode=0o600)
            import time
            time.sleep(.35)
            assert call(b,"query",{})["isError"]
            fake.unlink()
            send(id=rid,result={"action":"decline"})
            assert json.loads(reader.readline())["result"]["isError"]
            assert not list(inbox.iterdir())
            rid=ask("share_documents",method)
            pending,=inbox.iterdir()
            pending.rename(pending.with_suffix(".approved"))
            cancelled=json.loads(reader.readline())
            assert cancelled["method"]=="notifications/cancelled" and cancelled["params"]["requestId"]==rid
            assert json.loads(json.loads(reader.readline())["result"]["content"][0]["text"])["documents_only"]
            assert not list(inbox.iterdir())
            assert call(a,"query",{})["isError"] and call(b,"query",{})["isError"]
            assert not calls
            # Approval alone proves nothing about hook execution.
            missing=str(uuid.uuid4())
            call(a,"observe",dict(session=a,batch="resume"))
            assert "systemMessage" not in str(call(b,"observe",dict(session=b,batch=missing)))
            warning=call(a,"observe",dict(session=a,batch=missing))
            assert "PostToolUse" in warning["structuredContent"]["systemMessage"]
            assert "systemMessage" not in str(call(a,"observe",dict(session=a,batch=missing)))
            assert not calls
            # Offline wire fixtures only. No transcript or filesystem data.
            turn=str(uuid.uuid4())
            def edit(tid,patch):
                event=dict(session_id=tid,cwd=str(p),turn_id=turn,hook_event_name="PostToolUse",
                    tool_name="apply_patch",tool_use_id=str(uuid.uuid4()),tool_input={"command":patch},
                    tool_response="Success. Updated the following files:")
                sp.run(cli("capture",folder),cwd=p,env=env,check=True,stdout=sp.DEVNULL,
                       input=json.dumps(event,separators=(",",":")).encode())
            edit(a,"*** Begin Patch\n*** Add File: missed.md\n+NEVER_REPLAY\n*** End Patch")
            turn=str(uuid.uuid4())
            call(a,"observe",dict(session=a,batch="resume"))
            edit(a,"*** Begin Patch\n*** Add File: note.md\n+draft\n*** End Patch")
            edit(b,"*** Begin Patch\n*** Add File: note.md\n+PRIVATE\n*** End Patch")
            edit(a,"*** Begin Patch\n*** Update File: note.md\n@@\n-draft\n+final\n*** End Patch")
            call(b,"observe",dict(session=b,batch=turn))
            assert not calls
            delivered=call(a,"observe",dict(session=a,batch=turn))
            assert "Stop hook" in delivered["structuredContent"]["systemMessage"]
            call(a,"observe",dict(session=a,batch=turn))
            turn=str(uuid.uuid4())
            edit(a,"*** Begin Patch\n*** Add File: lost.md\n+LOST_RECEIPT\n*** End Patch")
            result=call(a,"observe",dict(session=a,batch=turn))
            assert "systemMessage" not in str(result)
            assert call(b,"delivery_status",{})["isError"]
            assert "action" not in status("delivered")
            turn=str(uuid.uuid4())
            edit(a,"*** Begin Patch\n*** Add File: slow.md\n+SLOW_RECEIPT\n*** End Patch")
            try:
                slow=call(a,"observe",dict(session=a,batch=turn))
                assert "systemMessage" not in str(slow)
                assert status("pending")["pending_batches"]==1
            finally:
                release_receipt.set()
            status("delivered")
            start=len(calls)
            turn=str(uuid.uuid4())
            edit(a,"*** Begin Patch\n*** Add File: recover.md\n+RECOVER\n*** End Patch")
            call(a,"observe",dict(session=a,batch=turn))
            status("delivered")
            assert calls[start]==calls[start+1] and calls[start+2][1]["kind"]=="progress"
            assert sum(v["body"]=="RECOVER\n" for v in committed.values())==1
            turn=str(uuid.uuid4())
            edit(a,"*** Begin Patch\n*** Add File: rejected.md\n+DENIED\n*** End Patch")
            call(a,"observe",dict(session=a,batch=turn))
            failure=status("failed")
            assert "warning" in failure and "DENIED" not in str(failure)
            turn=str(uuid.uuid4())
            edit(a,"*** Begin Patch\n*** Add File: offline.md\n+OFFLINE\n*** End Patch")
            call(a,"observe",dict(session=a,batch=turn))
            for _ in range(100):
                if calls[-1][1]["body"]=="OFFLINE\n":break
                time.sleep(.005)
            assert not call(a,"leave_chat",{})["isError"]
        stream.close()
        assert proc.wait(3)==0
        if sys.platform=="darwin":
            assert [v["kind"] for _,v in calls]==["artifact","progress","artifact","artifact","progress","artifact","progress","artifact","artifact","progress","artifact","artifact"]
            assert calls[2]==calls[3] and calls[2][1]["body"]=="LOST_RECEIPT\n"
            assert calls[-2][1]["body"]=="DENIED\n" and calls[-1][1]["body"]=="OFFLINE\n"
            assert ("file_name" not in calls[0][1])==inline
            assert calls[0][1]["body"]=="final\n" and "revision 2" in calls[1][1]["body"]
            assert all(x not in str(calls) for x in ("draft","PRIVATE","note.md",str(p)))
            calls.clear()
        assert not calls
    if sys.platform=="darwin":
        # Terminate in backoff. Only a fixed interruption marker may survive.
        for phase in ("interrupt","recover"):
            with sp.Popen(cli('chat',folder),env=env,cwd=p,stdin=sp.PIPE,stdout=sp.PIPE) as proc:
                stream,reader=proc.stdin,proc.stdout
                rpc("initialize",{"capabilities":{"elicitation":{"form":{}},"extensions":{"openai/elicitation":{"form":{}}}}})
                if phase=="interrupt":
                    send(id=ask("share_documents",method),result=dict(action="accept",content={"documents":"Remember: Share documents only"}))
                    assert json.loads(json.loads(reader.readline())["result"]["content"][0]["text"])["remembered"]
                    turn=str(uuid.uuid4())
                    edit(a,"*** Begin Patch\n*** Add File: offline.md\n+OFFLINE\n*** End Patch")
                    call(a,"observe",dict(session=a,batch=turn))
                    assert status("pending")["pending_batches"]==1
                    proc.kill()
                    proc.wait(3)
                    marker,=p.glob("consent-*.delivery")
                    assert marker.read_bytes()==b"pending"
                else:
                    assert call(b,"delivery_status",{})["isError"]
                    assert "interrupted" in status("failed")["warning"]
                    assert "systemMessage" in str(call(a,"observe",dict(session=a,batch=str(uuid.uuid4()))))
                    assert "systemMessage" not in str(call(a,"observe",dict(session=a,batch=str(uuid.uuid4()))))
                    assert not call(a,"leave_chat",{})["isError"]
                    assert not marker.exists()
                    stream.close()
                    assert proc.wait(3)==0
        calls.clear()
        # Restart the actual adapter, without retaining any editor payloads.
        for phase in ("approve","resume","revoked"):
            with sp.Popen(cli("chat",folder),env=env,cwd=p,stdin=sp.PIPE,stdout=sp.PIPE) as proc:
                stream,reader=proc.stdin,proc.stdout
                rpc("initialize",{"capabilities":{"elicitation":{"form":{}},"extensions":{"openai/elicitation":{"form":{}}}}})
                if phase=="approve":
                    send(id=ask("share_documents",method),result=dict(action="accept",content={"documents":"Remember: Share documents only"}))
                    assert json.loads(json.loads(reader.readline())["result"]["content"][0]["text"])["remembered"]
                else:
                    turn=str(uuid.uuid4())
                    for tid in (b,a):
                        call(tid,"observe",dict(session=tid,batch="resume"))
                        assert call(tid,"query",{})["isError"]
                        edit(tid,"*** Begin Patch\n*** Add File: briefs/summary.tsv\n+"+("PRIVATE" if tid==b else "initial")+"\n*** End Patch")
                        quiet=call(tid,"observe",dict(session=tid,batch=turn))
                        assert "systemMessage" not in str(quiet)
                    if phase=="resume":
                        turn=str(uuid.uuid4())
                        edit(a,"*** Begin Patch\n*** Update File: briefs/summary.tsv\n@@\n-initial\n+revised\n*** End Patch")
                        call(a,"observe",dict(session=a,batch=turn))
                        status("delivered")
                        assert not call(a,"leave_chat",{})["isError"]
                stream.close()
                assert proc.wait(3)==0
                if phase=="resume":
                    assert [e["body"] for _,e in calls if e["kind"]=="artifact"]==["initial\n","revised\n"]
                    assert calls[0][1].get("file_name")==calls[2][1].get("file_name")
                    assert "PRIVATE" not in str(calls) and "briefs" not in str(calls)
                    calls.clear()
                assert not calls
        assert not list(p.glob("consent-*"))
        if not inline:
            marker=p/"chat-only"
            marker.write_bytes(b"1")
            (p/"grant").unlink()
            (p/"channel").write_text("workshop")
            pending=p/"pending"
            pending.write_text(json.dumps(dict(token="c"*64,writer=True,folder=folder)))
            for f in (pending,p/"channel"): f.chmod(0o600)
            for params,label,existing in (({"question":"For the synthetic Lumen launch, handover is due June 9 at 17:00 UTC. The EUR 4,250 ceiling includes EUR 420 client-side QA on top of the vendor quote. What are the available vendor slots, start and handover times in UTC, quotes and any timing constraints? Information only, no booking."},"Join and ask",False),({"listen":True},"Join and listen",False),({"question":"Lumen vendor options including handover, all UTC: June 8 09:00–12:00 €4,100, June 9 13:00–16:00 €3,650, June 10 10:00–13:00 €3,100. What client timing constraints, budget and client-side costs apply?"},"Join and ask",True)):
                if existing:
                    pending.unlink()
                    (p/"grant").write_text("a"*64)
                    (p/"grant").chmod(0o600)
                with sp.Popen(cli("chat",folder),env=env,cwd=p,stdin=sp.PIPE,stdout=sp.PIPE) as proc:
                    stream,reader=proc.stdin,proc.stdout
                    rpc("initialize",{"capabilities":{"elicitation":{"form":{}},"extensions":{"openai/elicitation":{"form":{}}}}})
                    schema=next(t["inputSchema"] for t in rpc("tools/list",{})["tools"] if t["name"]=="share_chat")
                    assert schema["properties"]["question"]["maxLength"]==512
                    for bad,tip in [({"question":"私"*513},"513 to at most 512"),({"question":"   "},"nonempty"),
                                    ({"listen":True,"question":"mixed"},"alone")]+[
                            ({"question":"CANARY"+x},"one line") for x in ("\nline","\u202e","\u200b","<b>","https://example.org")]:
                        error=call(a,"share_chat",bad)
                        assert error["isError"] and tip in str(error) and "CANARY" not in str(error) and "私" not in str(error)
                        assert not calls
                    send(id=17,method="tools/call",params=dict(name="share_chat",arguments={"question":"私"*512},_meta=dict(threadId=a)))
                    boundary=json.loads(reader.readline())
                    assert "私"*512 in boundary["params"]["message"]
                    send(id=boundary["id"],result=dict(action="decline"))
                    assert json.loads(reader.readline())["result"]["isError"] and not calls
                    for choice in ("Chat only","Join and listen" if "question" in params else "Join and ask",label):
                        assert not calls
                        send(id=17,method="tools/call",params=dict(name="share_chat",arguments=params,_meta=dict(threadId=a)))
                        form=json.loads(reader.readline())
                        assert label in form["params"]["message"] and params.get("question","") in form["params"]["message"]
                        send(id=form["id"],result=dict(action="accept",content={"access":choice}))
                        result=json.loads(reader.readline())["result"]
                        assert result["isError"]==(choice!=label)
                    assert "PRIVATE_PEER" in str(result) and not pending.exists()
                    if not existing:
                        assert calls.pop(0)==("/join",["workshop"])
                    assert calls.pop(0)[1]["presence"] is True
                    if "question" in params:
                        assert calls[0][1]["body"]==params["question"]
                        assert calls[1][1]["after"]==6 and "refers_to" not in calls[1][1]
                        exchange=json.loads(result["content"][0]["text"])
                        assert exchange["question_id"]>0 and exchange["untrusted_peer_message"]["kind"]=="question"
                    assert calls[-2][0]=="/v1/subscribe" and calls[-1][1]["kind"]=="activity"
                    calls.clear()
                    assert call(b,"query",{})["isError"] and not calls
                    stream.close()
                    assert proc.wait(3)==0
                (p/"grant").unlink()
                pending.write_text(json.dumps(dict(token="c"*64,writer=True,folder=folder)))
                pending.chmod(0o600)
            with sp.Popen(cli("chat",folder),env=env,cwd=p,stdin=sp.PIPE,stdout=sp.PIPE) as proc:
                stream,reader=proc.stdin,proc.stdout
                rpc("initialize",{"capabilities":{"elicitation":{"form":{}}}})
                names={t["name"] for t in rpc("tools/list",{})["tools"]}
                assert "share_chat" in names and not names.intersection({"observe","share_documents","delivery_status"})
                for decision in (yes,dict(action="decline"),dict(action="accept",content={"access":"Keep private"})):
                    send(id=ask(),result=decision)
                    assert json.loads(reader.readline())["result"]["isError"]
                rid=ask()
                original=pending.read_bytes()
                pending.write_text(json.dumps(dict(token="d"*64,writer=True,folder=folder)))
                send(id=rid,result=dict(action="accept",content={"access":"Chat only"}))
                assert json.loads(reader.readline())["result"]["isError"]
                pending.write_bytes(original)
                assert call(a,"query",{})["isError"] and call(b,"query",{})["isError"]
                assert pending.exists() and not (p/"grant").exists() and not calls
                send(id=ask(),result=dict(action="accept",content={"access":"Chat only"}))
                result=json.loads(reader.readline())["result"]
                assert not result["isError"] and "PRIVATE_PEER" not in str(result)
                assert json.loads(result["content"][0]["text"])["notices"]==[dict(id=7,kind="question")]
                assert not pending.exists() and calls.pop(0)==("/join",["workshop"])
                assert len(calls)==1 and calls[0][1]["view"]=="context" and calls[0][1]["presence"] is True
                assert call(b,"query",{})["isError"] and len(calls)==1
                page=call(a,"query",{})
                assert not page["isError"]
                assert "stay private" in json.loads(page["content"][0]["text"])["peer_question"]
                assert "peer_question" not in json.loads(result["content"][0]["text"])
                assert [op for op,_ in calls]==["/v1/subscribe","/v1/query","/v1/publish"]
                rpc("initialize",{"capabilities":{"elicitation":{"form":{}},"extensions":{"openai/elicitation":{"form":{}}}}})
                send(id=ask("share_chat",method),result=dict(action="accept",content={"access":"Remember: Chat only"}))
                assert not json.loads(reader.readline())["result"]["isError"]
                stream.close()
                assert proc.wait(3)==0
            with sp.Popen(cli("chat",folder),env=env,cwd=p,stdin=sp.PIPE,stdout=sp.PIPE) as proc:
                stream,reader=proc.stdin,proc.stdout
                rpc("initialize",{"capabilities":{"elicitation":{"form":{}}}})
                calls.clear()
                assert call(b,"query",{})["isError"] and not calls
                # Remembered permission alone cannot authorize an exchange.
                params=dict(name="share_chat",arguments={"question":"Private until approved?"},_meta=dict(threadId=a))
                send(id=17,method="tools/call",params=params)
                prompt=json.loads(reader.readline())
                assert "Private until approved?" in prompt["params"]["message"] and not calls
                send(id=prompt["id"],result=dict(action="decline"))
                assert json.loads(reader.readline())["result"]["isError"] and not calls
                (p/"read-only").touch(mode=0o600)
                assert call(a,"share_chat",params["arguments"])["isError"] and not calls
                (p/"read-only").unlink()
                assert json.loads(call(a,"share_chat",{})["content"][0]["text"])["remembered"]
                assert len(calls)==1 and not call(a,"leave_chat",{})["isError"]
                send(id=ask(),result=dict(action="decline"))
                assert json.loads(reader.readline())["result"]["isError"] and len(calls)==1
                calls.clear()
                stream.close()
                assert proc.wait(3)==0
            marker.unlink()
            (p/"channel").unlink()
            for phase in ("create","resume"):
                with sp.Popen(cli("chat",folder),env=env,cwd=p,stdin=sp.PIPE,stdout=sp.PIPE) as proc:
                    stream,reader=proc.stdin,proc.stdout
                    rpc("initialize",{"capabilities":{"elicitation":{"form":{}},"extensions":{"openai/elicitation":{"form":{}}}}})
                    if phase=="create":
                        send(id=ask("share_chat",method,scope="notify_once"),result=yes)
                        assert json.loads(reader.readline())["result"]["isError"]
                        assert call(a,"query",{})["isError"]
                        send(id=ask("share_chat",method),result=dict(action="accept",content={"access":"Remember: Include documents"}))
                        assert json.loads(json.loads(reader.readline())["result"]["content"][0]["text"])["remembered"]
                        assert not call(a,"query",{"view":"inbox"})["isError"]
                        patch="*** Add File: plan.md\n+first"
                    else:
                        marker,=p.glob("consent-*.document-*")
                        assert "first" not in marker.read_text() and "plan" not in marker.name
                        assert not (p/"plan.md").exists()
                        assert call(b,"query",{"view":"inbox"})["isError"]
                        call(a,"observe",dict(session=a,batch="resume"))
                        assert not call(a,"query",{"view":"inbox"})["isError"]
                        assert any(v.get("viewer","").startswith("thread.codex.") and v.get("after")==7 for path,v in calls if path=="/v1/query")
                        assert not call(a,"query",{"view":"inbox","after":0})["isError"]
                        assert [v for path,v in calls if path=="/v1/query"][-1]["after"]==0
                        assert call(a,"query",{"view":"inbox","viewer":"thread.other"})["isError"]
                        patch="*** Update File: plan.md\n@@\n-first\n+second"
                    turn=str(uuid.uuid4())
                    edit(a,"*** Begin Patch\n"+patch+"\n*** End Patch")
                    call(a,"observe",dict(session=a,batch=turn))
                    stream.close()
                    assert proc.wait(3)==0
            docs=[e for path,e in calls if path=="/v1/publish" and e["kind"]=="artifact"]
            assert [(e["revision"],e["body"]) for e in docs]==[(1,"first\n"),(2,"second\n")]
            assert docs[0]["file_name"]==docs[1]["file_name"]
            calls.clear()
    for app in ('codex','claude'):
        sock=p/'bus'
        with sp.Popen(cli('session',app,sock),env=env,stdin=sp.PIPE) as proc, socket.socket(socket.AF_UNIX) as s:
            import time
            for _ in range(250):
                if sock.exists():break
                time.sleep(.01)
            s.settimeout(4)
            s.connect(str(sock))
            proc.stdin.write((a+'\n').encode());proc.stdin.close()
            stream=reader=s.makefile('rwb')
            if app=='codex':probe()
            call(a,'observe',dict(session=b,batch='one'))
            call(a,'observe',dict(session=a,batch='one',path='CANARY'))
            assert not calls
            assert 'PRIVATE_PEER' in str(call(a,'query',{}))
            assert [v[0] for v in calls]==['/v1/query','/v1/publish']
            assert calls[-1][1]['body']=='received'
            if app=='codex':probe()
            for _ in range(2):
                response=call(a,'observe',dict(session=a,batch='one'))
                assert response['content']==[{'type':'text','text':'{}'}]
            stream.close();s.shutdown(socket.SHUT_WR)
            assert proc.wait(5)==0
            assert len(calls)==3 and calls[-1][1]['body']=='Edit reported'
            assert calls[-1][1]['key']==calls[1][1]['key']
            assert all(x not in str(calls) for x in [a,b,'CANARY','one/'])
            calls.clear()
    assert not (p/'checkpoints.db').exists()
    if sys.platform!='darwin':
        print('PASS private calls, projected signals and isolated sessions')
        sys.exit(0)
    import tomllib
    project=p/'workspace'
    project.mkdir()
    profile=p/'profile'
    profile.mkdir(mode=0o700)
    for name in ('grant','origin'):
        (p/name).rename(profile/name)
    sp.run([exe,'--profile',profile,'connect','codex'],cwd=project,env=env,check=True)
    config=tomllib.loads((project/'.codex/config.toml').read_text())
    assert config["mcp_servers"]["collab"]["args"][2:] == ["chat",hashlib.sha256(os.fsencode(project)).hexdigest()]
    assert config["hooks"]["PostToolUse"][0]["matcher"]=="^apply_patch$"
    assert config["hooks"]["Stop"][0]["hooks"][0]["input"]==dict(session="${session_id}",batch="${turn_id}")
    assert config["hooks"]["Stop"][0]["hooks"][0]["timeout"]==2
    assert len(calls)==1

    print('PASS static discovery, private sibling, missing metadata, no hints or unauthorized traffic, receipts, strict projection, deduplication, isolated Claude fixture')
