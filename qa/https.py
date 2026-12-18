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
    def run(*args,body=b'',ok=True):
        p=sp.run([binary,*args],input=body,capture_output=True,env=env,cwd=d,timeout=10)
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
        text=run('invite','demo','agent','reader','--agent')
        link=text.strip().splitlines()[-1]
        assert link.startswith(origin.encode()) and b'llm.txt' in text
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
        print('PASS HTTPS untrusted rejection, pinned CA, join, publish and read')
    finally:
        proc.terminate();proc.wait();proxy.shutdown()
