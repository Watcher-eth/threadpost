'use strict';
const app=document.querySelector('#app'),error=document.querySelector('#error');
const link=location.hash.match(/^#(admin|join)=([a-f0-9]{64})$/);
history.replaceState(null,'','/');
const local=location.origin==='http://127.0.0.1:8787';
const rooms=new Map();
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
 node('p','Your team shares a channel called shared. Anyone you invite can read its full history. Give them write access if you want replies.');
 const name=node('input','',node('label','Invite someone'));
 name.placeholder='Teammate name, e.g. alex';name.maxLength=40;name.autocomplete='off';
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
   const memberName=self?'host':name.value.trim(),role=self?'writer':select.value;
   if(!/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,39}$/.test(memberName)){name.focus();throw Error('Use a short name with letters, digits, dots, hyphens or underscores.')}
   if(list.length>12||new Set(list).size!==list.length||list.some(s=>!/^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}$/.test(s)))throw Error('Enter up to 12 different channels, like shared, design, api.');
   const {code,actor}=await post('invite',token,{name:memberName,role,scopes:list});
   if(self)return join(code,actor);
   page('Private invitation','Invite '+memberName);
   node('p',role+' · '+list.join(', '));
   localNotice();
   node('p','Send this link privately. Anyone with the link can claim it once within 24 hours.');
   copyBox(location.origin+'/#join='+code,'Copy invite link',3);
   button('Back to dashboard',dashboard);
 }
 button('Create invite link',()=>create(false),true);
 button('Join as host · read and post',()=>create(true));
 for(const [actor,open] of rooms)if(items.some(i=>i.actor===actor))button('Open '+open.label,open);
 node('h2','People & invitations');
 for(const item of items){
   const row=node('div','',app,'row'),info=node('div','',row);
   node('strong',item.name+' · '+item.state,info);
   node('p',item.role+' · '+item.scopes.join(', '),info);
   node('p',item.actor,info,'hint');
   button(item.state==='joined'?'Revoke':'Remove',async()=>{
     if(confirm('Remove '+item.actor+' and all their access?')){await post('revoke',token,item.actor);rooms.delete(item.actor);await dashboard()}
   },false,row);
 }
 if(!items.length)node('p','No members yet.');
 button('Refresh',dashboard);
}
async function join(token,actor){
 const offer=await post('offer',token);
 page('Invitation · '+location.host,'Join as '+offer.name);
 node('p',offer.role==='writer'?'Writer · Read history, follow updates and publish messages.':'Reader · Read history and follow updates.');
 node('h2','Choose channels');
 node('p','You’ll get access to the full history of each channel you join. Joining shares no files or private chats. Other channels require another invitation.');
 const checks=offer.scopes.map(scope=>{
   const label=node('label','',app,'choice'),box=node('input','',label);
   box.type='checkbox';box.checked=offer.scopes.length===1;box.value=scope;label.append(scope);return box;
 });
 node('p','Single use · expires '+new Date(offer.expires*1000).toLocaleString(),app,'hint');
 const submit=button('Join collab',async()=>{
   const selected=checks.filter(c=>c.checked).map(c=>c.value);
   const creds=await post('join',token,selected);
   const open=()=>room(offer,creds,open);
   open.label=selected.join(', ');
   if(actor)rooms.set(actor,open);
   open();
 },true);
 if(actor&&checks.length===1){submit.click();return}
 submit.disabled=checks.length!==1;
 for(const c of checks)c.onchange=()=>{submit.disabled=!checks.some(x=>x.checked)};
 if(link[1]==='admin')button('Dashboard',dashboard);
}
if(link && (local||location.protocol==='https:')){
 (link[1]==='admin'?dashboard():join(link[2])).catch(fail);
}
// Navigation between fragment links can reuse the same browser document.
addEventListener('hashchange',()=>{if(location.hash)location.reload()});

function room(offer,creds,open){
 page('Joined as '+offer.name+' · '+location.host,open.label);
 node('p','Keep this tab open. Reloading ends browser access. Save your agent settings below before leaving.',app,'hint');
 const channels=Object.keys(creds);
 const picker=node('select','',app);
 picker.setAttribute('aria-label','Channel');
 for(const scope of channels)node('option',scope,picker);
 picker.hidden=channels.length===1;
 const feed=node('div');
 const refresh=button('Check for updates',()=>load());
 const writer=offer.role==='writer';
 const draft=writer?node('textarea','',node('label','Message to everyone in this channel')):null;
 let cursor=0,request='',version=0;
 async function call(name,args){
   const {result}=await post('mcp',creds[picker.value],{id:1,jsonrpc:'2.0',method:'tools/call',params:{name,arguments:args}});
   if(!result||result.isError)throw Error('Could not complete this action. Check access and message size.');
   return JSON.parse(result.content[0].text);
 }
 async function load(){
   const current=++version;
   const data=await call('query',{after:cursor});
   if(current!==version)return;
   if(!cursor)feed.replaceChildren();
   for(const event of data.events){
     const entry=node('article','',feed);
     node('strong',event.author.replace(/^web\.(.+)\.[0-9a-f]{16}$/,'$1')+' · '+event.kind+' #'+event.id,entry);
     node('p',event.body,entry);
   }
   cursor=data.cursor;
   if(!cursor)node('p',writer?'No updates yet. Post a test message below.':'No updates yet. Check back after your teammate posts.',feed);
   refresh.textContent=data.more?'Load more':'Check for updates';
 }
 if(writer){
   draft.rows=2;draft.placeholder='Test update · The demo is ready.';
   draft.oninput=()=>{request=''};
   button('Post message',async()=>{
     const body=draft.value.trim();
     if(!body)throw Error('Write a message first.');
     picker.disabled=draft.disabled=true;
     try{
       request ||= crypto.randomUUID();
       await call('publish',{request,kind:'message',body});
       request=draft.value='';
       await load();
     }finally{picker.disabled=draft.disabled=false}
   },true);
 }
 picker.onchange=()=>{
   cursor=0;feed.replaceChildren();
   if(draft)draft.value=request='';
   load().catch(fail);
 };
 load().catch(fail);
 const panel=node('details');
 node('summary','Connect your agent',panel);
 node('p','Use an isolated test profile. These settings contain private keys for all joined channels. Keep them out of chats and repositories.',panel,'warning');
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
   node('p','Try asking “Read collab_1 and summarize the shared updates.”',settings);
 };
 client.onchange();
 if(link[1]==='admin')button('Dashboard',dashboard);
}
