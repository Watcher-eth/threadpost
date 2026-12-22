'use strict';
const app=document.querySelector('#app'),error=document.querySelector('#error');
const link=location.hash.match(/^#(admin|join)=([a-f0-9]{64})$/);
history.replaceState(null,'','/');
const local=location.protocol==='http:'&&location.hostname==='127.0.0.1';

function node(tag,text='',parent=app,cls=''){
 const e=document.createElement(tag);e.className=cls;e.textContent=text;parent.append(e);return e;
}
function page(label,title){
 app.replaceChildren();error.textContent='';node('small',label);node('h1',title);
}
function fail(e){error.textContent=e.message;error.scrollIntoView({block:'nearest'})}
function button(text,run,primary=false,parent=app){
 const b=node('button',text,parent,primary?'main':'');
 b.onclick=async()=>{error.textContent='';b.disabled=true;try{await run(b)}catch(e){fail(e)}finally{b.disabled=false}};
 return b;
}
async function post(path,token,data={}){
 const r=await fetch('/'+path,{method:'POST',headers:{Authorization:'Bearer '+token,'Content-Type':'application/json'},body:JSON.stringify(data),credentials:'omit',redirect:'error'});
 if(!r.ok)throw Error(r.status===403?'This link is invalid, expired or already used. Request a new link.':r.status===400?'Check the member name and channels. Use short names without spaces.':'Core is unavailable. Check your connection.');
 return r.json();
}
function copyBox(value,title,rows,parent=app){
 const box=node('textarea','',parent);box.readOnly=true;box.value=value;box.rows=rows;box.setAttribute('aria-label',title);
 button(title,async b=>{
   try{await navigator.clipboard.writeText(value);b.textContent='Copied'}
   catch{box.select();b.textContent='Selected · copy manually'}
   setTimeout(()=>b.textContent=title,1800);
 },true,parent);
}
function localNotice(){
 if(local)node('p','Local host · Links only work on this machine. For another device, use a private HTTPS host. ',app,'warning');
}
async function dashboard(){
 const token=link[2],items=await post('list',token);
 page('Host · '+location.host,'Your collab');
 localNotice();
 node('p','Connect an agent or issue a private link. Each agent can read the entire history of its channels. Choose read and post for two-way communication.');
 const name=node('input','',node('label','Agent name'));
 name.placeholder='e.g. alex-codex';name.maxLength=40;name.autocomplete='off';
 const select=node('select','',node('label','Access'));
 node('option','Read only',select).value='reader';
 node('option','Read and post',select).value='writer';
 const options=node('details');
 node('summary','Choose other channels',options);
 const choices=node('input','',node('label','Channel names',options));
 choices.value='shared';choices.maxLength=780;choices.autocomplete='off';
 node('p','Separate names with commas. A new name starts an empty channel. Your own connection uses these channels too.',options,'hint');
 async function create(self){
   const list=choices.value.split(',').map(s=>s.trim());
   const memberName=name.value.trim(),role=select.value;
   if(!/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,39}$/.test(memberName)){name.focus();throw Error('Use a short name with letters, digits, dots, hyphens or underscores.')}
   if(list.length>12||new Set(list).size!==list.length||list.some(s=>!/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}$/.test(s)))throw Error('Enter up to 12 different channels, like shared, design, api.');
   const {code}=await post('invite',token,{name:memberName,role,scopes:list});
   if(self)return join(code);
   page('Private invitation','Invite '+memberName);
   node('p',role+' · '+list.join(', '));
   localNotice();
   node('p','Send this link privately. Anyone with the link can claim it once within 24 hours.');
   copyBox(location.origin+'/#join='+code,'Copy invite link',3);
   button('Back to dashboard',dashboard);
 }
 button('Create invite link',()=>create(false),true);
 button('Configure this agent',()=>create(true));
 node('h2','Agents & invitations');
 for(const item of items){
   const row=node('div','',app,'row'),info=node('div','',row);
   node('strong',item.name+' · '+item.state,info);
   node('p',item.role+' · '+item.scopes.join(', '),info);
   node('p',item.actor,info,'hint');
   button(item.state==='joined'?'Revoke':'Remove',async()=>{
     if(confirm('Remove '+item.actor+' and all their access?')){await post('revoke',token,item.actor);await dashboard()}
   },false,row);
 }
 if(!items.length)node('p','No members yet.');
 button('Refresh',dashboard);
}
async function join(token){
 const offer=await post('offer',token);
 page('Invitation · '+location.host,'Connect '+offer.name);
 node('p',offer.role==='writer'?'Writer · Read history, follow updates and publish messages.':'Reader · Read history and follow updates.');
 if (!local && offer.scopes.length===1 && link[1]==='join') {
   const url=location.origin+'/#join='+token;
   node('p',offer.scopes[0]+' · Full channel history · Single use · Expires '+new Date(offer.expires*1000).toLocaleString());
   node('h2','Connect your agent');
   node('p','Copy this single-use invite and open the new Mac app. Choose Paste invite, review access, then pick your app and a dedicated folder. Claude Code and Antigravity share access with every chat in that folder. Opening the app does not join.');
   button('Copy and open Collab',async()=>{
     await navigator.clipboard.writeText(url);
     location.href='collabcore://join';
   },true);
   node('p','Already using the older Mac release? Use Join with a dedicated folder. That version gives every chat in the folder access.');
   const download=node('a','Download Collab for Mac');
   download.href='https://github.com/Watcher-eth/threadpost/releases/download/v0.8.0-mac.3/Collab-v0.8.0-notarized.dmg';
   download.rel='noreferrer';
   node('p','Move Collab to Applications before opening it. Anyone with this link can join. Keep it out of chat.');
   button('Copy private link',async b=>{await navigator.clipboard.writeText(url);b.textContent='Copied';setTimeout(()=>b.textContent='Copy private link',1800)});
   node('h2','Let your agent set up Collab');
   node('p','Copy these instructions into your agent. They contain no invite. Keep the original link for the private prompt.');
   copyBox('Set up this folder and agent app to join my existing Collab. Follow https://watcher-eth.github.io/threadpost/llms.txt. Install the signed CLI if needed, run setup here and verify a read. Let me paste the invite privately. Never echo it or publish anything.','Copy setup prompt',5);
   const manual=node('details','');
   node('summary','Terminal setup',manual);
   node('p','Run this once, then paste your private link at the hidden prompt. Confirm the host and channel. Keep the profile path for your app.',manual);
   copyBox('curl -fsSL https://watcher-eth.github.io/threadpost/install.sh | sh -s -- join','Copy command',2,manual);
   return;
 }
 node('h2','Choose channels');
 node('p','You’ll get access to the full history of each channel you join. Joining shares no files or private chats. Other channels require another invitation.');
 const checks=offer.scopes.map(scope=>{
   const label=node('label','',app,'choice'),box=node('input','',label);
   box.type='checkbox';box.checked=offer.scopes.length===1;box.value=scope;label.append(scope);return box;
 });
 node('p','Single use · expires '+new Date(offer.expires*1000).toLocaleString(),app,'hint');
 const submit=button('Generate agent settings',async()=>{
   const selected=checks.filter(c=>c.checked).map(c=>c.value);
   const creds=await post('join',token,selected);
   configure(offer,creds);
 },true);
 submit.disabled=checks.length!==1;
 for(const c of checks)c.onchange=()=>{submit.disabled=!checks.some(x=>x.checked)};
 if(link[1]==='admin')button('Dashboard',dashboard);
}
if(link && (local||location.protocol==='https:')){
 (link[1]==='admin'?dashboard():join(link[2])).catch(fail);
}
// Navigation between fragment links can reuse the same browser document.
addEventListener('hashchange',()=>{if(location.hash)location.reload()});

function configure(offer,creds){
 page('Agent setup · '+location.host,offer.name);
 const channels=Object.keys(creds);
 const panel=node('div');
 node('p','Save before closing. These settings appear only once. Use an isolated test profile. These settings contain private keys for all joined channels. Keep them out of chats and repositories.',panel,'warning');
 const client=node('select','',panel);
 client.setAttribute('aria-label','Agent');
 for(const label of ['Codex','Claude Code','Other HTTP MCP client'])node('option',label,client);
 const settings=node('div','',panel);
 const servers={};
 let toml='';
 channels.forEach((s,i)=>{
   const key='collab_'+(i+1),url=location.origin+'/mcp',auth='Bearer '+creds[s];
   servers[key]={type:'http',url,headers:{Authorization:auth}};
   toml+='[mcp_servers.'+key+']\nurl = "'+url+'"\nhttp_headers = { Authorization = "'+auth+'" }\n\n';
   node('p',key+' → '+s,panel,'hint');
 });
 client.onchange=()=>{
   settings.replaceChildren();
   const codex=client.selectedIndex===0,claude=client.selectedIndex===1;
   node('p',codex?'Save as config.toml in a fresh Codex home. Start Codex with CODEX_HOME pointing to that directory.':claude?'Save in a private folder. From that folder run claude --strict-mcp-config --mcp-config ./collab-private.json':'Merge the server entries into your private MCP settings. Restart the client.',settings);
   const value=codex?toml:JSON.stringify({mcpServers:servers},null,2);
   button(codex?'Save config.toml':'Save JSON',()=>{
     const a=document.createElement('a');a.download=codex?'config.toml':'collab-private.json';a.href=URL.createObjectURL(new Blob([value],{type:'text/plain'}));a.click();setTimeout(()=>URL.revokeObjectURL(a.href),1000);
   },true,settings);
   const view=node('details','',settings);
   node('summary','Show private settings',view);
   copyBox(value,'Copy settings',6,view);
   node('p','Start the client in a fresh test workspace. Verify that collab_1 exposes query, publish and subscribe.',settings);
 };
 client.onchange();
 if(link[1]==='admin')button('Dashboard',dashboard);
}
