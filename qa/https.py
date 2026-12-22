"""Private HTTPS with an ephemeral CA and a local reverse proxy."""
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
        p=sp.run([binary,*args],input=body,capture_output=True,env=env,cwd=cwd,timeout=10)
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
        assert args[2]=='tools' and profile.parent==root.resolve()/'profiles'
        assert (profile/'grant').read_bytes() not in config.read_bytes()+result
        assert invite.strip() not in config.read_bytes()
        assert not config.stat().st_mode & 0o077
        req=b'{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"query","arguments":{"view":"index"}}}\n'
        run(*args,body=req,ok=False)
        reply=json.loads(run(*args,body=req,cwd=folder))
        assert not reply['result'].get('isError')
        assert json.loads(reply['result']['content'][0]['text'])['events'][0]['id']==1
        run('--profile',profile,'connect','codex',cwd=folder,ok=sys.platform=='darwin')
        run('--profile',profile,'connect','claude',cwd=folder)
        if sys.platform=='darwin':
            assert 'mcp_servers.collab' in (folder/'.codex/config.toml').read_text()
        else:
            assert not (folder/'.codex/config.toml').exists()
        assert json.loads((folder/'.mcp.json').read_text())['mcpServers']['collab']['args'][1]==str(profile)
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
        # Execute exactly the generated stdio registrations, without a provider
        # login. No fake chat IDs, local model, socket broker or tool bridge.
        def desktop(app,rel):
            project=Path(d)/("QA "+app)
            project.mkdir()
            invite=run("invite","demo","qa-"+app,"writer","--link")
            run("join","--app",app,"--ca",d+"/ca.pem",body=invite,cwd=project)
            path=project/rel
            server=json.loads(path.read_bytes())["mcpServers"]["collab"]
            assert set(server)==({"command","args","type"} if app=="claude" else {"command","args"})
            assert server.get("type","stdio")=="stdio" and Path(server["command"]).samefile(binary)
            args=server["args"]
            assert args[2:4]==["shared-folder",app] and invite.strip() not in path.read_bytes()
            assert (Path(args[1])/"grant").read_bytes() not in path.read_bytes()
            def rpc(method,params):
                return json.dumps(dict(id=1,jsonrpc="2.0",method=method,params=params)).encode()+b"\n"
            def call(tool,fail=False,**body):
                resp=json.loads(run(*args,body=rpc("tools/call",dict(name=tool,arguments=body)),cwd=project))["result"]
                assert resp["isError"]==fail
                if not fail:return json.loads(resp["content"][0]["text"])
            before=len(wire)
            discovery=rpc("initialize",{})+rpc("tools/list",{})
            listed=run(*args,body=discovery,cwd=project)
            assert [v["name"] for v in json.loads(listed.splitlines()[-1])["result"]["tools"]]==["query","subscribe","publish"]
            run(*args,body=discovery,cwd=d,ok=False)
            call("query",True,viewer="thread.other")
            call("publish",True,kind="message",body="PRIVATE",request="bad",key="forged")
            assert len(wire)==before
            def detach():
                path.unlink()
                before=len(wire)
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
        print("PASS Claude Code and Antigravity registrations, silent discovery, dedicated folder scope and direct HTTPS exchange")
        print('PASS HTTPS untrusted rejection, pinned CA, join, publish and read')
    finally:
        proc.terminate();proc.wait();proxy.shutdown()
