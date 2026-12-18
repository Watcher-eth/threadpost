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
        import hashlib,secrets
        from concurrent.futures import ThreadPoolExecutor
        marker=secrets.token_hex(24)
        env['PRIVATE_CANARY']=marker
        (Path(d)/'.env').write_text(marker)
        (Path(d)/'unrelated-thread').write_text(marker)
        contract=b'{"expiresAt":"nullable for lifetime only"}\n'
        approved=hashlib.sha256(contract).hexdigest()
        run('source','demo','ci','--artifact',approved)
        runner_link=next((root/'hosts/demo').glob('source-ci-*.txt')).read_bytes()
        run('join','runner',*args,'--ca','ca.pem',body=runner_link)
        def runner(*cmd,**kw):
            return run('--profile','runner',*cmd,**kw)
        def peer(*cmd,**kw):
            return run('--profile','peer',*cmd,**kw)
        runner('query',ok=False)
        run('broker','runner',Path(d)/'no-source-socket',ok=False)
        runner('publish',body=b'{"kind":"message","body":"no","request":"x"}',ok=False)
        peer('publish',body=b'{"kind":"progress","body":"started","revision":8,"request":"fake"}',ok=False)
        run('--profile','peer','track','8','--','/bin/sh','-c','exit 0',ok=False)
        # Neither stdout nor stderr is the release pipe. The child cannot inherit the ambient secret.
        job="""test -z "$PRIVATE_CANARY" || exit 7
cat .env
cat unrelated-thread >&2
printf '%s' "$1" >&3"""
        with ThreadPoolExecutor(1) as pool:
            wait=pool.submit(peer,'subscribe',body=b'{"after":1,"kind":"progress","wait_ms":5000}')
            runner('track','8','--ref','1','--','/bin/sh','-c',job,'ci',marker,ok=False)
            first=json.loads(wait.result())['events'][0]
            assert first['body']=='started' and first['refs']==[1]
        runner('track','8','--','/bin/sh','-c','printf "%s" "$1" >&3; exit 1','ci',contract.decode(),ok=False)
        runner('track','8','--','/bin/sh','-c','head -c 100000 /dev/zero >&3',ok=False)
        ticket=json.loads(runner('track','8','--ref','1','--','/bin/sh','-c',job,'ci',contract.decode()))
        rows=json.loads(peer('query',body=b'{"after":1}'))['events']
        assert [x['body'] for x in rows]==['started','fail']*3+['started','pass',contract.decode()]
        assert all(x['revision']==8 for x in rows)
        assert rows[-1]['sha256']==approved and rows[-1]['refs']==[ticket['check']]
        assert rows[-2]['refs']==[ticket['progress']]
        assert ticket['artifact']==rows[-1]['id']
        assert marker.encode() not in b''.join(wire)
        assert all(marker.encode() not in f.read_bytes() for f in root.rglob('*') if f.is_file() and not f.is_symlink())
        # Bypass local client checks with benign synthetic payloads to verify the server independently.
        pub=dict(kind='artifact',body='different',revision=8,request='rejected',refs=[ticket['check']])
        runner('publish',body=json.dumps(pub).encode(),ok=False)
        pub.update(body=contract.decode(),revision=9)
        runner('publish',body=json.dumps(pub).encode(),ok=False)
        run('source','demo','checks')
        run('join','checks',*args,'--ca','ca.pem',body=next((root/'hosts/demo').glob('source-checks-*.txt')).read_bytes())
        run('--profile','checks','track','9','--','/bin/sh','-c','exit 0')
        run('source','demo','bad','--checks','unit,unit',ok=False)
        run('source','demo','reports','--checks','unit,contract')
        run('join','reports',*args,'--ca','ca.pem',body=next((root/'hosts/demo').glob('source-reports-*.txt')).read_bytes())
        def reports(*cmd,**kw):
            return run('--profile','reports',*cmd,**kw)
        reports('track','10','--','/usr/bin/true',ok=False)
        digests=set()
        for rev,passed in [(10,False),(11,True)]:
            receipt=json.loads(reports('track',str(rev),'--','/bin/sh','-c',
                'test -z "$PRIVATE_CANARY" && echo "$1" && echo "$1" >&2','test',marker,
                '--next','/bin/sh','-c','exit 0' if passed else 'exit 1',ok=passed))
            rows=json.loads(peer('query',body=json.dumps({'after':receipt['progress']}).encode()))['events']
            check,artifact=rows
            assert check['body']==('pass' if passed else 'fail')
            assert artifact['refs']==[check['id']] and artifact['id']==receipt['artifact']
            assert artifact['sha256']==hashlib.sha256(artifact['body'].encode()).hexdigest()
            digests.add(artifact['sha256'])
            assert json.loads(artifact['body'])==dict(schema='checks.v1',revision=rev,checks=dict(unit=True,contract=passed))
        assert len(digests)==2 and marker.encode() not in b''.join(wire)
        # Fresh parent so a duplicate-child rejection cannot mask policy errors.
        def send(kind,body,ref,ok=True):
            doc=dict(kind=kind,body=body,revision=12,request=secrets.token_hex(8),refs=[ref] if ref else [])
            result=reports('publish',body=json.dumps(doc).encode(),ok=ok)
            if ok:return json.loads(result)['id']
        parent=send('check','pass',send('progress','started',None))
        good=artifact['body'].replace('11','12')
        for bad in [artifact['body'],good+' ',good.replace('true','false'),good.replace('unit','other'),good[:-1]+',"extra":"x"}']:
            send('artifact',bad,parent,False)
        send('artifact',good,parent)
        print('PASS automatic typed reports, negative policy checks and privacy canary')
        actor=next(x['actor'] for x in json.loads(run('list','demo')) if x['name']=='ci')
        run('revoke','demo',actor)
        runner('track','9','--','/bin/sh','-c','touch ran',ok=False)
        assert not (Path(d)/'ran').exists()
        print('PASS live progress, failure, bounded approved artifact, digest, isolated inputs, source policy, revocation')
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
