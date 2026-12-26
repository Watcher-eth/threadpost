"""Private HTTPS with an ephemeral CA and a local reverse proxy."""
import hashlib
import re
import shlex
import uuid
import http.client
import http.server
import json
import os
from pathlib import Path
import socket
import ssl
import subprocess as sp
import sys
import tempfile
import threading
import time

assert __debug__
binary=Path(sys.argv[1]).resolve()
native_dialogs='--native-dialogs' in sys.argv[2:]

wire=[]
class Proxy(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        peer=http.client.HTTPConnection('127.0.0.1',port)
        data=self.rfile.read(int(self.headers['content-length']))
        wire.append(data)
        peer.request('POST',self.path,data,dict(self.headers))
        r=peer.getresponse()
        self.send_response(r.status)
        self.send_header('Content-Type','application/json')
        self.end_headers()
        self.wfile.write(r.read())
        peer.close()
    def log_message(self,*args): pass

with tempfile.TemporaryDirectory() as d:
    env={'HOME':d,'PATH':'/no-commands'}
    def run(*args,body=b'',ok=True,cwd=d):
        p=sp.run([binary,*args],input=body,capture_output=True,env=env,cwd=cwd,timeout=150 if native_dialogs else 10)
        assert (p.returncode==0)==ok,(args,p.stderr[:100])
        return p.stdout
    def sslcmd(args):
        sp.run(['openssl',*args.split()],cwd=d,stdout=sp.DEVNULL,stderr=sp.DEVNULL,check=True)
    sslcmd('req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=qa -keyout ca.key -out ca.pem -addext basicConstraints=critical,CA:TRUE')
    sslcmd('req -newkey rsa:2048 -nodes -subj /CN=localhost -keyout tls.key -out server.csr')
    (Path(d)/'ext').write_text('subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n')
    sslcmd('x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -out tls.pem -days 1 -extfile ext')
    ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(d+'/tls.pem',d+'/tls.key')
    with socket.socket() as test:
        test.bind(('127.0.0.1',0))
        port=test.getsockname()[1]
    proxy=http.server.ThreadingHTTPServer(('127.0.0.1',0),Proxy)
    proxy.socket=ctx.wrap_socket(proxy.socket,server_side=True)
    threading.Thread(target=proxy.serve_forever,daemon=True).start()
    origin='https://127.0.0.1:'+str(proxy.server_port)
    run('init','demo','--origin',origin,'--port',str(port),'--ca','ca.pem')
    root=Path(d)/'.local/share/collab-core'
    link=next((root/'hosts/demo').glob('invite-*.txt')).read_bytes()
    proc=sp.Popen([binary,'serve','demo'],env=env)
    try:
        time.sleep(.2)
        # Real Rust adapters and Core. Only the provider's JSON-RPC frames are synthetic.
        if sys.platform=="darwin":
            import select
            wake_link=run("invite","demo","wake","writer","wake","--link")
            run("join","wake","--origin",origin,"--channel","wake","--ca","ca.pem",body=wake_link)
            (Path(d)/"wake"/"chat-only").write_text("1")
            folder=hashlib.sha256(os.fsencode(Path(d).resolve())).hexdigest()
            if "--t3-module" in sys.argv:
                import shutil
                module=Path(sys.argv[sys.argv.index("--t3-module")+1]).resolve()
                sp.run([shutil.which("bun"),Path(__file__).with_name("t3-reply.ts").resolve(),module,binary,folder],cwd=d,env=env,check=True,timeout=50)
                sys.exit(0)
            t3="--t3" in sys.argv
            cmd=[binary,"--profile","wake","t3-chat" if t3 else "chat",folder]
            def rpc(child,**frame):
                child.stdin.write(json.dumps(dict(jsonrpc="2.0",**frame)).encode()+b'\n')
                child.stdin.flush()
                return receive(child)
            def receive(child):
                assert select.select([child.stdout],[],[],5)[0],"missing adapter frame"
                return json.loads(child.stdout.readline())
            def tool(child,meta,name,**args):
                return rpc(child,id=2,method="tools/call",params=dict(name=name,arguments=args,_meta=meta))
            def approve(child,meta,question,choice,offered):
                form=tool(child,meta,"share_chat",question=question)
                access=form["params"]["requestedSchema"]["properties"]["access"]
                options=[{"const":v} for v in access["enum"]] if t3 else access["oneOf"]
                assert (wake in [o["const"] for o in options])==offered
                result=rpc(child,id=form["id"],result=dict(action="accept",content=dict(access=choice)))["result"]
                if result["isError"]: return None
                return json.loads(result["content"][0]["text"])
            def adapter():
                return sp.Popen(cmd,env=env,cwd=d,stdin=sp.PIPE,stdout=sp.PIPE,bufsize=0)
            wake="Join and ask + resume once"
            key="t3code/replyWake" if t3 else "openai/replyWake"
            handle=uuid.uuid4().hex
            a={"threadId":str(uuid.uuid4()),key:handle}
            b={"threadId":str(uuid.uuid4())}
            with adapter() as account, adapter() as vendor:
                for child in (vendor,account):
                    ext={"openai/elicitation":{"form":{}}}
                    if t3: ext={key:dict(version=1,threadId=(a if child==account else b)["threadId"])}
                    elif child==account: ext[key]={"version":1}
                    rpc(child,id=1,method="initialize",params={"capabilities":{"elicitation":{"form":{}},"extensions":ext}})
                before=len(wire)
                if t3:
                    assert tool(account,b,"share_chat",question="Denied")["result"]["isError"]
                    assert tool(vendor,a,"share_chat",question="Denied")["result"]["isError"]
                    assert "error" in rpc(account,id=3,method="initialize",params={})
                    assert approve(account,{"threadId":a["threadId"],"openai/replyWake":handle},"Denied",wake,False) is None
                else:
                    assert approve(vendor,a,"Denied",wake,False) is None
                    assert approve(account,b,"Denied",wake,False) is None
                assert len(wire)==before
                asked=approve(account,a,"Which room?",wake,True)
                assert asked["resume_once"] and asked["question_id"]==1
                assert tool(account,b,"query",view="inbox")["result"]["isError"]
                peer=approve(vendor,b,"Cedar seats 34. When?", "Join and ask",False)
                assert peer["reply"]==dict(kind="reply",refs=[1])
                idle=151 if "--late-reply" in sys.argv else .25
                start=len(wire)
                assert not select.select([account.stdout],[],[],idle)[0]
                for payload in wire[start:]:
                    notice=json.loads(payload)
                    assert notice["view"]=="notices" and notice["kind"]=="reply" and notice["refers_to"]==1
                print(f"PASS {idle}s idle, {len(wire)-start} long-poll renewals, no frames")
                answer=tool(vendor,b,"publish",**peer["reply"],request="response",body="Cedar")
                event=json.loads(answer["result"]["content"][0]["text"])["id"]
                signal=receive(account)
                if t3: assert signal==dict(jsonrpc="2.0",method="notifications/t3code/replyWake",params=dict(handle=handle))
                else: assert signal==dict(jsonrpc="2.0",method="notifications/openai/replyWake",params=dict(handle=handle,question=1,event=event))
                assert all(handle.encode() not in payload for payload in wire)
                tool(vendor,b,"publish",**peer["reply"],request="again",body="Cedar again")
                assert not select.select([account.stdout],[],[],.25)[0]
                read=tool(account,a,"query",id=event)
                assert json.loads(read["result"]["content"][0]["text"])["events"][0]["body"]=="Cedar"
                # Repeated approval must not let an old answer spend another turn.
                repeated=approve(account,{**a,key:uuid.uuid4().hex},"Which room?",wake,True)
                assert repeated["question_id"]==1 and repeated["resume_once"] is False
                account.stdin.close()
                vendor.stdin.close()
            print("PASS one scoped reply signal, no question/receipt/duplicate wake or handle on HTTPS")
            if "--wake-only" in sys.argv: sys.exit(0)
        args=['--origin',origin,'--channel','demo']
        run('join','denied',*args,body=link,ok=False)
        run('join','peer',*args,'--ca','ca.pem',body=link)
        run('--profile','peer','publish',body=b'{"body":"ok","kind":"message","request":"first"}')
        assert json.loads(run('--profile',root/'profiles/demo/codex','query'))['events'][0]['body']=='ok'
        quick=run('invite','demo','one-link','reader','--link')
        assert quick.startswith((origin+'/#join=').encode())
        run('join',body=quick,ok=False)
        joined=run('join','--ca','ca.pem',body=quick)
        assert quick.strip() not in joined
        profile=next((root/'profiles').glob('peer-*'))
        assert json.loads(run('--profile',profile,'query'))['events'][0]['body']=='ok'
        run('join','--ca','ca.pem',body=quick,ok=False)
        # A conflicting project must leave the single-use invitation redeemable.
        folder=Path(d)/'Team plans'
        folder.mkdir()
        config=folder/'.cursor/mcp.json'
        config.parent.mkdir()
        config.write_text('existing')
        invite=run('invite','demo','desktop','reader','--link')
        join=['join','--app','cursor','--ca',d+'/ca.pem']
        run(*join,body=invite,ok=False,cwd=folder)
        assert config.read_text()=='existing'
        config.unlink()
        result=run(*join,body=invite,cwd=folder)
        assert b'Read verified' in result and invite.strip() not in result
        server=json.loads(config.read_text())['mcpServers']['collab']
        args=server['args']
        profile=Path(args[1])
        assert profile.parent==root.resolve()/'profiles'
        assert (profile/'grant').read_bytes() not in config.read_bytes()+result
        assert invite.strip() not in config.read_bytes()
        assert not config.stat().st_mode & 0o077
        req=b'{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"query","arguments":{"view":"index"}}}\n'
        run(*args,body=req,ok=False)
        reply=json.loads(run(*args,body=req,cwd=folder))
        if sys.platform=="darwin":
            assert args[2:4]==["thread-tools","cursor"] and reply["result"]["isError"]
            rules=json.loads((folder/'.cursor/hooks.json').read_text())["hooks"]
            rule=rules["preToolUse"][1]
            prefix=f"collab_{args[4][:12]}_"
            name="MCP:"+prefix+"query"
            assert rule["failClosed"] and re.fullmatch(rule["matcher"],name)
            shared=str(uuid.uuid4())
            grant=(profile/"grant").read_text().strip()
            key="thread.cursor."+hashlib.sha256(f"chat/{origin}/{grant}/cursor/{shared}".encode()).hexdigest()[:24]
            consent=profile/("consent-"+hashlib.sha256(f"{args[4]}/{key}/false".encode()).hexdigest())
            consent.write_text("chat")
            consent.chmod(0o600)
            def hook(chat,**extra):
                frame=dict(conversation_id=chat,generation_id=str(uuid.uuid4()),workspace_roots=[str(folder.resolve())],hook_event_name="preToolUse",tool_use_id="test",tool_name=name,tool_input={"view":"index"},**extra)
                return json.loads(run(*shlex.split(rule["command"])[1:],body=json.dumps(frame).encode(),cwd=folder))
            assert hook(str(uuid.uuid4()))["permission"]=="deny"
            assert hook(shared,subagent_id="child")["permission"]=="deny"
            request=json.loads(req)
            request["params"]["name"]=prefix+"query"
            def query():
                return json.loads(run(*args,body=json.dumps(request).encode()+b'\n',cwd=folder))
            assert query()["result"]["isError"]
            request["params"]["arguments"].update(hook(shared)["updated_input"])
            reply=query()
            assert query()["result"]["isError"]
            request["params"]["arguments"].update(hook(shared)["updated_input"])
            consent.unlink()
            assert query()["result"]["isError"]
            print("PASS Cursor hook, private sibling, child, one-use proof and revocation")
        else:
            assert args[2]=="tools"
        assert not reply['result'].get('isError')
        assert json.loads(reply['result']['content'][0]['text'])['events'][0]['id']==1
        run('--profile',profile,'connect','codex',cwd=folder,ok=sys.platform=='darwin')
        run('--profile',profile,'connect','claude',cwd=folder,ok=sys.platform=='darwin')
        if sys.platform=='darwin':
            assert 'mcp_servers.collab' in (folder/'.codex/config.toml').read_text()
        else:
            assert not (folder/'.codex/config.toml').exists()
        if sys.platform=='darwin': assert json.loads((folder/'.mcp.json').read_text())['mcpServers']['collab']['args'][1]==str(profile)
        run('create','conflict','--app','cursor',cwd=folder,ok=False)
        assert not (root/'hosts/conflict').exists()
        assert len(json.loads(run('--profile',profile,'query'))['events'])==1
        print('PASS folder join, settings conflict, app query, wrong folder denial, profile reuse and no published setup events')
        text=run('invite','demo','agent','reader','--agent')
        link=text.strip().splitlines()[-1]
        assert link.startswith(origin.encode()) and text.count(link)==1
        prompt=text.splitlines()[0]
        assert b'llms.txt' in prompt and b'Never repeat' in prompt
        assert b'private stdin' in prompt and b'install.sh | sh -s -- join' in prompt
        docs=Path(__file__).resolve().parents[1]/'docs'
        guide=(docs/'llms.txt').read_bytes()
        assert guide==(docs/'llm.txt').read_bytes()
        assert guide.index(b'## Join') < guide.index(b'## Start')
        assert prompt.split(b'prompt: ')[-1] in guide
        broker=sp.Popen([binary,'join','--ca','ca.pem','--broker'],env=env,cwd=d,stdin=sp.PIPE,stderr=sp.PIPE,stdout=sp.PIPE)
        try:
            broker.stdin.write(link);broker.stdin.close()
            import select
            for _ in range(50):
                if select.select([broker.stderr],[],[],.2)[0]:
                    line=os.read(broker.stderr.fileno(),4096)
                    assert link not in line
                    if b'--socket ' in line: break
            bus=Path(line.split(b'--socket ')[1].split()[0].decode())
            assert json.loads(run('--socket',bus,'query'))['events'][0]['body']=='ok'
            run('--socket',bus,'publish',body=b'{"kind":"message","request":"x","body":"no"}',ok=False)
        finally:
            broker.terminate();broker.wait()
            if 'bus' in locals() and bus.parent.name.startswith('collab-') and bus.is_socket():
                bus.unlink();bus.parent.rmdir()
        print('PASS agent invitation, broker handoff, scoped read and write denial')
        # Provider-shaped events, real generated registrations and HTTPS host.
        # Use --native-dialogs to exercise real approvals. No provider login or model.
        if sys.platform!='darwin': sys.exit(0)
        link=run('invite','demo','exchange','writer','exchange','--link')
        run('join','pair','--origin',origin,'--channel','exchange','--ca','ca.pem',body=link)
        p=Path(d)/'pair'
        (p/'chat-only').write_text('1')
        folder=hashlib.sha256(os.fsencode(Path(d).resolve())).hexdigest()
        def exchange(text,profile="pair",tid=None,action="Join and ask"):
            with sp.Popen([binary,'--profile',profile,'chat',folder],env=env,cwd=d,stdin=sp.PIPE,stdout=sp.PIPE) as child:
                def step(**kw):
                    child.stdin.write(json.dumps(dict(jsonrpc="2.0",**kw)).encode()+b'\n')
                    child.stdin.flush()
                    return json.loads(child.stdout.readline())
                step(id=1,method='initialize',params={'capabilities':{'elicitation':{'form':{}},'extensions':{'openai/elicitation':{'form':{}}}}})
                meta={'threadId':tid or str(uuid.uuid4())}
                if text is None:
                    result=step(id=2,method='tools/call',params=dict(name='query',arguments=dict(view='inbox'),_meta=meta))['result']
                    if result['isError']:
                        child.stdin.close()
                        return None
                else:
                    form=step(id=2,method='tools/call',params=dict(name='share_chat',arguments=dict(question=text),_meta=meta))
                    assert text in form['params']['message']
                    assert action in [b['const'] for b in form['params']['requestedSchema']['properties']['access']['oneOf']]
                    result=step(id=form['id'],result=dict(action='accept',content={'access':action}))['result']
                child.stdin.close()
                assert not result['isError']
                return json.loads(result['content'][0]['text'])
        from concurrent.futures import ThreadPoolExecutor
        with ThreadPoolExecutor(2) as pool:
            messages=['23 guests at 11:15. Which room?', 'Cedar seats 34. When?']
            a,b=pool.map(exchange,messages)
            assert a['untrusted_peer_message']['body']==messages[1] and b['untrusted_peer_message']['body']==messages[0],(a,b)
            print('reciprocal exchange verified',a['question_id'],b['question_id'])
        link=run('invite','demo','delayed','writer','delayed','--link')
        run('join','async','--origin',origin,'--channel','delayed','--ca','ca.pem',body=link)
        (Path(d)/'async'/'chat-only').write_text('1')
        first=str(uuid.uuid4())
        before=len(wire)
        queued=exchange(messages[0],"async",first,"Remember: Join and ask")
        assert queued["remembered"] and queued["question_id"]==1 and "saved" in queued["status"]
        assert json.loads(wire[-1])["wait_ms"]==0 and len(wire)==before+3
        late=exchange(messages[1],"async")
        assert late["untrusted_peer_message"]["body"]==messages[0]
        before=len(wire)
        assert exchange(None,"async") is None and len(wire)==before
        assert exchange(None,"async",first)["events"][0]["body"]==messages[1]
        assert exchange(None,"async",first)["events"]==[]
        print("PASS offline exchange, isolated restart and inbox checkpoint")
        def desktop(app,rel):
            project=Path(d).resolve()/("QA "+app)
            project.mkdir()
            claude=app=="claude"
            hooks=project/(".claude/settings.local.json" if claude else ".agents/hooks.json")
            hooks.parent.mkdir()
            hooks.write_text("KEEP")
            invite=run("invite","demo","qa-"+app,"writer","--link")
            join=["join","--app",app,"--ca",d+"/ca.pem"]
            run(*join,body=invite,cwd=project,ok=False)
            assert hooks.read_text()=="KEEP"
            hooks.unlink()
            run(*join,body=invite,cwd=project)
            path=project/rel
            server=json.loads(path.read_bytes())["mcpServers"]["collab"]
            assert Path(server["command"]).samefile(binary)
            args=server["args"]
            assert args[2:4]==["thread-tools",app]
            profile=Path(args[1])
            grant=(profile/"grant").read_text().strip()
            for f in (path,hooks):
                assert grant.encode() not in f.read_bytes() and invite.strip() not in f.read_bytes()
            rules=json.loads(hooks.read_bytes())["hooks" if claude else "collab"]
            shared,private=str(uuid.uuid4()),str(uuid.uuid4())
            def hook(tool,body,session=shared,edit=False,child=False,response=None,err=""):
                event="PostToolUse" if edit else "PreToolUse"
                name=tool if edit else ("mcp__collab__" if claude else "mcp_collab_")+tool
                cid=str(uuid.uuid4())
                if claude:
                    e=dict(session_id=session,cwd=str(project),hook_event_name=event,tool_use_id=cid,tool_name=name,tool_input=body,tool_response=response)
                    if child:e["agent_id"]="sub"
                else:
                    e=dict(cwd=str(project),conversationId=session,workspacePaths=[str(project)],lastUserInput="PRIVATE",rootConversationId=private if child else session,hookEventName=event,toolCall=dict(name=name,args=body,id=cid),error=err,result="PRIVATE")
                rule,=[v for v in rules[event] if re.fullmatch(v["matcher"],name)]
                exe,*cmd=shlex.split(rule["hooks"][0]["command"])
                assert Path(exe).samefile(binary)
                out=json.loads(run(*cmd,body=json.dumps(e).encode(),cwd=project))
                if edit:return out
                return out.get("hookSpecificOutput",{}).get("updatedInput",out.get("overwrite",{})).get("collab_proof")
            def rpc(method,params):
                return json.dumps(dict(id=1,jsonrpc="2.0",method=method,params=params)).encode()+b"\n"
            def invoke(tool,body,fail):
                resp=json.loads(run(*args,body=rpc("tools/call",dict(name=tool,arguments=body)),cwd=project))["result"]
                assert resp["isError"]==fail,(app,tool,resp.get("isError"))
                if not fail:return json.loads(resp["content"][0]["text"])
            def call(tool,fail=False,**body):
                proof=hook(tool,body)
                assert proof,(app,tool)
                return invoke(tool,dict(body,collab_proof=proof),fail)
            before=len(wire)
            discovery=rpc("initialize",{})+rpc("tools/list",{})
            listed=run(*args,body=discovery,cwd=project)
            assert len(json.loads(listed.splitlines()[-1])["result"]["tools"])==5
            run(*args,body=discovery,cwd=d,ok=False)
            assert hook("query",{}) is None
            invoke("query",{},True)
            invoke("query",dict(collab_proof="bogus"),True)
            def digest(s):return hashlib.sha256(s.encode()).hexdigest()
            key=f"thread.{app}."+digest(f"chat/{origin}/{grant}/{app}/{shared}")[:24]
            consent=profile/("consent-"+digest(f"{args[4]}/{key}/false"))
            if native_dialogs:
                print("Select Chat + documents for synthetic",app,flush=True)
                assert call("share_chat")["access"]=="both"
            else:
                consent.write_text("chat")
                consent.chmod(0o600)
                assert call("share_chat")["access"]=="chat"
            assert hook("query",{},private) is None and hook("query",{},child=True) is None
            proof=hook("query",{})
            invoke("query",dict(collab_proof=proof,limit=1),True)
            invoke("query",dict(collab_proof=proof),True)
            expired=hook("query",{})
            ticket,=profile.glob("call-*")
            os.utime(ticket,(1,1))
            invoke("query",dict(collab_proof=expired),True)
            call("query",True,viewer="thread.other")
            call("publish",True,kind="message",body="PRIVATE",request="bad",key="forged")
            doc=str(project/"Draft.md")
            def create(text,**kw):
                if claude:
                    hook("Write",dict(file_path=doc,content=text),edit=True,response=dict(filePath=doc,type="create",content=text),**kw)
                else:
                    hook("write_file",dict(Path=doc,Content=text,Overwrite=False,Append=False),edit=True,**kw)
            if not native_dialogs:
                create("PRIVATE")
                consent.write_text("both")
            create("PRIVATE",session=private)
            create("PRIVATE",child=True)
            if claude:
                hook("Write",dict(file_path=doc,content="PRIVATE"),edit=True,response=dict(filePath=doc,type="update"))
            else:
                create("PRIVATE",err="failed")
                hook("write_file",dict(Path=doc,Content="PRIVATE",Overwrite=True,Append=False),edit=True)
            assert len(wire)==before
            create("Room A")
            assert len(wire)==before+2,(app,len(wire)-before)
            if claude:
                hook("Edit",dict(file_path=doc,old_string="Room A",new_string="Room B"),edit=True,response=dict(filePath=doc,originalFile="Room A"))
            else:
                hook("edit_file",dict(Path=doc,Target="Room A",Replacement="Room B"),edit=True)
            docs=[json.loads(v) for v in wire[before:] if json.loads(v).get("kind")=="artifact"]
            assert [(v["revision"],v["body"]) for v in docs]==[(1,"Room A"),(2,"Room B")],app
            assert docs[0]["file_name"]==docs[1]["file_name"] and "Draft" not in docs[0]["file_name"]
            if claude and not native_dialogs:
                watcher=rules['PostToolUse'][1]['hooks'][0]
                assert watcher['asyncRewake'] and watcher['async'] and watcher['timeout']>3600
                assert watcher['command']==str(binary)
                executable=[watcher['command'],*watcher['args']]
                payload=dict(session_id=private,cwd=str(project),tool_name='mcp__collab__publish',hook_event_name='PostToolUse',tool_use_id='test',tool_response='PRIVATE')
                silent=sp.run(executable,input=json.dumps(payload).encode(),capture_output=True,env=env,cwd=project,timeout=4)
                assert (silent.returncode,silent.stdout,silent.stderr)==(0,b'',b'')
            def detach():
                proof=hook("query",{})
                before=len(wire)
                assert call("leave_chat")["access"]=="private"
                invoke("query",dict(collab_proof=proof),True)
                assert hook("query",{}) is None
                create("PRIVATE")
                hooks.unlink()
                run(*args,body=discovery,cwd=project,ok=False)
                assert len(wire)==before
            return call,detach
        claude,detach_claude=desktop("claude",".mcp.json")
        anti,detach_anti=desktop("antigravity",".agents/mcp_config.json")
        for sender,receiver in ((claude,anti),(anti,claude)):
            question=sender("publish",kind="question",body="Where?",request="q")["id"]
            inbox=receiver("subscribe",view="inbox",kind="question",wait_ms=1000)
            assert any(e["id"]==question and e["body"]=="Where?" for e in inbox["events"])
            answer=receiver("publish",kind="reply",body="Hall B",request="a",refs=[question])["id"]
            assert sender("query",view="inbox",kind="reply",refers_to=question)["events"][0]["id"]==answer
        assert not any(b"PRIVATE" in b or str(Path(d)).encode() in b for b in wire)
        detach_claude()
        detach_anti()
        print("PASS Claude Code and Antigravity registrations, silent discovery, synthetic thread isolation, one-use calls, draft recovery, revocation and direct HTTPS exchange")
        print('PASS HTTPS untrusted rejection, pinned CA, join, publish and read')
    finally:
        proc.terminate();proc.wait();proxy.shutdown()
