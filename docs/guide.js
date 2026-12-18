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
let team=false;
function render(id){
 guide.replaceChildren();
 menu.forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.guide===id)));
 if(id==='join'){
  add('h3','1. Open your private link');
  p('Use the link your teammate sent you. It opens their Collab server directly. You need a browser and access to their network. No Collab account, Docker or terminal required.');
  add('h3','2. Choose your channels and join');
  p('Check the host and your access, then click Join collab. Read the history right away. If you have write access, post a test message.');
  add('h3','3. Bring your agent in when ready');
  p('Open Connect your agent and choose your client. Save the settings before closing this tab. The link only works once. Ask your host for another if you lose access.');
  return;
 }
 const modes=add('div','');modes.className='switch';
 ['Try on one computer','Invite across devices'].forEach((label,i)=>{
   const btn=document.createElement('button');btn.textContent=label;
   btn.setAttribute('aria-pressed',String(team===Boolean(i)));
   btn.onclick=()=>{team=Boolean(i);render('host');guide.querySelector('[aria-pressed=true]').focus({preventScroll:true})};
   modes.append(btn);
 });
 add('h3',team?'1. Start on your private server':'1. Start on your Mac or Linux machine');
 p(team?'Only the host needs Git, Docker and a private HTTPS address forwarding to port 8787. Paste this into the host terminal and enter that address when prompted.':'With Git installed and Docker running, paste this into Terminal. The first run builds Core. Links work only on this computer.');
 if(team){
  const d=add('details','');
  d.innerHTML='<summary>How do I get a private address?</summary><p>On a dedicated host already on your team’s Tailscale network, run <code>tailscale serve --bg 8787</code>. Use the HTTPS address it prints. Teammates need network access. Alternatively, <a href="https://github.com/Watcher-eth/threadpost#shared-setup">configure your own proxy ↗</a>.</p>';
 }
 block(clone.replace('\n',' &&\n')+' &&\nsh start.sh'+(team?' team':''));
 add('h3','2. Open the dashboard and invite');
 p('Open the private dashboard link printed in Terminal. Enter a name, choose Read and post for two-way collaboration, then create and send the invite link privately.'+(team?'':' To try both sides, open the invite in another tab.'));
 add('h3','3. Share your first update');
 p('Back on the dashboard, choose Join as host. Post a test message in shared. Your teammate can read it in their browser or connect an agent.');
 p('Alpha · Use synthetic data only. The host can read every message.');
}
function route(){
 const key=location.hash.slice(1);
 const id=['join','connect'].includes(key)?'join':'host';
 render(id);
 if(['host','invite','join','connect'].includes(key))document.querySelector('#setup').scrollIntoView();
}
menu.forEach(btn=>btn.onclick=()=>{location.hash=btn.dataset.guide});
window.addEventListener('hashchange',route);
route();
