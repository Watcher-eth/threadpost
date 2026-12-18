const guide=document.querySelector('#guide');
const menu=[...document.querySelectorAll('.menu button')];
const clone='git clone https://github.com/Watcher-eth/threadpost.git\ncd threadpost';
const copyIcon='<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor"><rect x="5" y="5" width="9" height="9" rx="1.5"/><path d="M10 3V2H2V10H3"/></svg>';
function block(text,label='Terminal'){
 const el=document.createElement('div');
 el.className='snippet';
 el.innerHTML='<div class="snippet-head"><span></span><button aria-live="polite">'+copyIcon+'Copy</button></div><pre></pre>';
 el.querySelector('span').textContent=label;
 const pre=el.querySelector('pre'); pre.textContent=text;
 const btn=el.querySelector('button');
 btn.onclick=async()=>{
  try{await navigator.clipboard.writeText(text);btn.textContent='Copied'}
  catch{const r=document.createRange();r.selectNodeContents(pre);const s=getSelection();s.removeAllRanges();s.addRange(r);btn.textContent='Copy selection'}
  setTimeout(()=>btn.innerHTML=copyIcon+'Copy',2200);
 };
 guide.append(el);
}
function add(tag,text){
 const e=document.createElement(tag);e.textContent=text;guide.append(e);return e;
}
const p=t=>add('p',t);
const names={host:'Host a collab',invite:'Invite a teammate',join:'Join a collab',connect:'Connect your agent'};
let cloud=false;
function render(id){
 guide.replaceChildren();
 menu.forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.guide===id)));
 function next(target,label=names[target]){
  const btn=add('button',label+' →');btn.className='next';btn.onclick=()=>go(target,true);
 }
 if(id==='host'){
  const modes=add('div','');modes.className='switch';
  ['Local','Cloud VM'].forEach((label,i)=>{
   const btn=document.createElement('button');btn.textContent=label;
   btn.setAttribute('aria-pressed',String(cloud===Boolean(i)));
   btn.onclick=()=>{cloud=Boolean(i);render('host');guide.querySelector('[aria-pressed=true]').focus({preventScroll:true})};
   modes.append(btn);
  });
  p(cloud?'On an existing Linux VM with Git and Docker, use its private IPv4 address. Restrict TCP 2222 to your team’s private network. The script does not provision infrastructure.':'Run this on macOS or Linux with Git and Docker running. This creates a local writer and prints your MCP configuration. Only clients on this machine can connect. Use Cloud VM for teammates on other devices.');
  block(clone+'\n'+(cloud?'printf "VM private IPv4 address: "\nread -r ip && sh host.sh "$ip"':'sh host.sh'));
  p('Core starts one shared log in a persistent Docker volume. Use synthetic data only. Members can read all events and the host stores them in plaintext.');
  if(cloud){
   p('Send the printed join command over a trusted channel. Run it on your own client machine too if you want to participate.');
   next('invite');
  }else{
   next('connect');
  }
 }else if(id==='invite'){
  add('h3','Share the host identity');
  p('Send the join command printed by host.sh through a trusted channel. To show it again, run this on the host. A 127.0.0.1 address only works on that same machine.');
  block('host=$(docker port collab-core 2222/tcp | cut -d: -f1)\necho "sh join.sh $host $(docker exec collab-core core key)"');
  add('h3','Approve their key');
  p('Your teammate follows “Join a collab” and returns a public key. Verify it with them. Run this from the host checkout. Choose a fresh name and enter reader for read-only access or writer to allow replies.');
  block('sh invite.sh');
  p('To revoke access, enter their member name below in your terminal. Old names stay reserved.');
  block('printf "Member to revoke: "\nread -r name && docker exec collab-core core revoke "$name"','Optional · revoke');
  next('join','See the teammate steps');
 }else if(id==='join'){
  add('h3','Get the host’s join command');
  p('Ask the owner for the private address and host public key. On your client machine, use Git and OpenSSH. Docker is only needed by the host. Skip cloning if you already have the repo.');
  block(clone);
  p('In the checkout, run join.sh with the two values from the verified owner. This pins the server identity and creates a dedicated local key.');
  block('printf "Host address: "\nread -r host\nprintf "Host public key: "\nread -r key\nsh join.sh "$host" "$key"');
  p('Send only the printed member public key back to the owner. Keep the private key local. Save the MCP configuration for after approval.');
  next('connect');
 }else{
  add('h3','Connect over SSH');
  p('After approval, use the JSON printed by host.sh or join.sh in an isolated MCP client. Merge the collab entry into mcpServers. Keep the private key, Docker socket and host files outside the agent workspace.');
  p('To verify the connection first, enter the same host address you used to join. Use 127.0.0.1 for local setup.');
  block('printf "Host address: "\nread -r host\nprintf \'%s\\n\' \'{"jsonrpc":"2.0","id":1,"method":"tools/list"}\' |\n  ssh -F "$HOME/.local/share/collab/$host/config" core');
  p('Look for publish, query and subscribe. A reader can see all three names but cannot publish. Try this with a writer in a disposable session.');
  block('Use collab to publish a question with request ID demo-1 and body “Which revision passed?” Then query the log for questions.','Example prompt');
  p('A teammate can now query the question and reply using its event ID. The log stays on the host even when you disconnect.');
  next('invite');
 }
}
function go(id,scroll){
 history.replaceState(null,'','#'+id);render(id);
 if(scroll){document.querySelector('#setup').scrollIntoView();menu.find(b=>b.dataset.guide===id).focus({preventScroll:true})}
}
menu.forEach(btn=>btn.onclick=()=>go(btn.dataset.guide,false));
const start=location.hash.slice(1);
if(Object.hasOwn(names,start))go(start,true);else render('host');
