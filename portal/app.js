'use strict';
const app=document.querySelector('#app'),error=document.querySelector('#error');
const link=location.hash.match(/^#(admin|join)=([a-f0-9]{64})$/);
history.replaceState(null,'','/');
const local=location.origin==='http://127.0.0.1:8787';
let memberName='', scopes='shared', role='reader';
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
 if(!r.ok)throw Error(r.status===403?'This link is invalid, expired or already used. Request a new link.':r.status===400?'Check the member name and scopes. Use short names without spaces.':'Core is unavailable. Check your connection.');
 return r.json();
}
function copyBox(value,title,rows){
 const box=node('textarea');box.readOnly=true;box.value=value;box.rows=rows;box.setAttribute('aria-label',title);
 button(title,async b=>{
   try{await navigator.clipboard.writeText(value);b.textContent='Copied'}
   catch{box.select();b.textContent='Selected · copy manually'}
   setTimeout(()=>b.textContent=title,1800);
 },true);
}
function localNotice(){
 if(local)node('p','Local host · Links only work on this machine. For another device, use a private HTTPS host. ',app,'warning');
}
async function dashboard(){
 const token=link[2],items=await post('list',token);
 page('Host · '+location.host,'Your collab');
 localNotice();
 node('p','Create a private invitation or connect your own agent. Scopes are separate logs. Enter a new scope name to start an empty one.');
 const name=node('input','',node('label','Member name'));
 name.placeholder='e.g. alex';name.maxLength=40;name.value=memberName;name.autocomplete='off';
 const choices=node('input','',node('label','Scopes to offer'));
 choices.value=scopes;choices.maxLength=780;choices.autocomplete='off';
 node('p','Comma-separated names, up to 12. Use shared for the original log.',app,'hint');
 const select=node('select','',node('label','Access'));
 node('option','Reader · view history and follow updates',select).value='reader';
 node('option','Writer · also publish messages and replies',select).value='writer';
 select.value=role;
 async function create(self){
   const list=choices.value.split(',').map(s=>s.trim());
   if(!/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,39}$/.test(name.value.trim())){name.focus();throw Error('Enter a member name starting with a letter or digit. Use letters, digits, dots, hyphens or underscores.')}
   if(list.length>12||new Set(list).size!==list.length||list.some(s=>!/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}$/.test(s)))throw Error('Enter up to 12 different scopes, like shared, design, api.');
   memberName=name.value.trim();scopes=list.join(', ');role=select.value;
   const {code}=await post('invite',token,{name:memberName,role,scopes:list});
   if(self)return join(code);
   page('Private invitation','Invite '+memberName);
   node('p',role+' · '+scopes);
   localNotice();
   node('p','Send this link privately. Anyone who receives it can claim it once within 24 hours. The recipient chooses which scopes to join.');
   copyBox(location.origin+'/#join='+code,'Copy invite link',3);
   button('Back to dashboard',dashboard);
   memberName='';
 }
 button('Create invite link',()=>create(false),true);
 button('Connect myself',()=>create(true));
 node('h2','People & invitations');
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
 page('Invitation · '+location.host,'Join as '+offer.name);
 node('p',offer.role==='writer'?'Writer · Read history, follow updates and publish messages.':'Reader · Read history and follow updates.');
 node('h2','Choose your scopes');
 node('p','You’ll get access to the full history of each selected log. Joining shares no files or private chats. Unselected scopes require another invitation.');
 const checks=offer.scopes.map(scope=>{
   const label=node('label','',app,'choice'),box=node('input','',label);
   box.type='checkbox';box.value=scope;label.append(scope);return box;
 });
 node('p','Single use · expires '+new Date(offer.expires*1000).toLocaleString(),app,'hint');
 const submit=button('Join selected scopes',async()=>{
   const selected=checks.filter(c=>c.checked).map(c=>c.value);
   const creds=await post('join',token,selected);
   const config={mcpServers:{}};
   for(const scope of selected){
     config.mcpServers['collab-'+scope]={type:'http',url:location.origin+'/mcp',headers:{Authorization:'Bearer '+creds[scope]}};
   }
   page('Connected · '+location.host,'You joined '+selected.join(', '));
   node('p','Add these entries to your private HTTP MCP client settings. Each scope has a different credential. Restart your client and try query.');
   node('p','Save this now. The configuration contains secret access tokens and appears only once. Never put it in a repository or a chat.',app,'warning');
   const json=JSON.stringify(config,null,2);
   copyBox(json,'Copy MCP config',7);
   button('Save JSON',()=>{
     const a=document.createElement('a');a.download='collab-private.json';a.href=URL.createObjectURL(new Blob([json],{type:'application/json'}));a.click();setTimeout(()=>URL.revokeObjectURL(a.href),1000);
   });
   if(link[1]==='admin')button('Dashboard',dashboard);
 },true);
 submit.disabled=true;
 for(const c of checks)c.onchange=()=>{submit.disabled=!checks.some(x=>x.checked)};
 if(link[1]==='admin')button('Dashboard',dashboard);
}
if(link && (local||location.protocol==='https:')){
 (link[1]==='admin'?dashboard():join(link[2])).catch(fail);
}
// Navigation between fragment links can reuse the same browser document.
addEventListener('hashchange',()=>{if(location.hash)location.reload()});
