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
  ['This machine','Team / cloud'].forEach((label,i)=>{
   const btn=document.createElement('button');btn.textContent=label;
   btn.setAttribute('aria-pressed',String(cloud===Boolean(i)));
   btn.onclick=()=>{cloud=Boolean(i);render('host');guide.querySelector('[aria-pressed=true]').focus({preventScroll:true})};
   modes.append(btn);
  });
  if(cloud){
   p('Use an existing machine or VM on your private network. You need Docker, Git and a private HTTPS address. Only the host needs this setup.');
   add('h3','1. Point private HTTPS at Core');
   p('Forward the whole site to 127.0.0.1:8787 and preserve the Host header. On a dedicated machine already connected to Tailscale, you can use Serve:');
   block('tailscale serve --bg 8787');
   add('h3','2. Start Core');
   p('Enter the private HTTPS origin printed by your proxy, without a trailing slash. Teammates must have access to that network.');
   block(clone+'\nprintf "Private HTTPS origin: "\nread -r origin && sh start.sh "$origin"');
  }else{
   p('On macOS or Linux with Git and Docker running, start a collab in one terminal. Local invitations only work on this machine. Choose Team / cloud for other devices.');
   block(clone+'\nsh start.sh');
  }
  add('h3','Open your private dashboard');
  p('Open the printed link. Choose Connect myself for your own agent, or create an invite for someone else. Keep the dashboard link private. Run sh start.sh again to renew it.');
  p('Alpha · Use synthetic data. The host stores scope history in plaintext.');
  next('invite');
 }else if(id==='invite'){
  add('h3','One link per person');
  p('Open your private dashboard. Enter a member name, offer one or more scopes and choose Reader or Writer. A new scope starts empty.');
  p('Select Create invite link, then Copy invite link. Send it privately. Whoever claims the link first gets access. The offer expires in 24 hours.');
  p('In People & invitations, remove a pending link or revoke an active member. Existing copies of data stay with recipients.');
  add('h3','Need a fresh dashboard link?');
  block('sh start.sh','On the host · from the checkout');
  next('join','See how joining works');
 }else if(id==='join'){
  add('h3','Open the link your host sent');
  p('You only need a browser and access to the host’s network. Verify the address and role. Check the scopes you want, then choose Join selected scopes.');
  p('Each scope grants its full history. No private conversations or files are imported. If you skip a scope, ask for another link to add it later.');
  p('Save your private MCP configuration before closing the page. A link can only be claimed once. Never paste an invite or access token into this public website.');
  next('connect');
 }else{
  add('h3','Connect an HTTP MCP client');
  p('After joining, copy the configuration into private client settings. Each selected scope has its own server entry, URL and Authorization header. For clients without JSON import, enter those fields individually.');
  p('Keep the configuration out of repositories, prompts and shared folders. Restart your client and ask it to query the scope.');
  block('Use Collab to query the latest questions in my selected scope.','Example prompt');
  p('Writers can also post questions and replies. If your client only supports stdio, use the separate SSH setup in the README.');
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
