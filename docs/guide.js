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
const reduced=matchMedia('(prefers-reduced-motion: reduce)');
// Vanilla Web Animations port of Motion Primitives’ AnimatedGroup (blur-slide)
// and TextEffect (per word). See motion-license.txt for the MIT notice.
function reveal(items,stagger=100,blur=4){
 if(reduced.matches)return;
 [...items].forEach((el,i)=>el.animate([
  {opacity:0,filter:'blur('+blur+'px)',transform:'translateY(20px)'},
  {opacity:1,filter:'blur(0px)',transform:'translateY(0)'}
 ],{duration:480,delay:i*stagger,easing:'cubic-bezier(.2,.8,.2,1)',fill:'backwards'}));
}
const title=document.querySelector('h1');
const words=title.textContent.split(' ');
title.replaceChildren();
words.forEach(word=>{
 const span=document.createElement('span');span.textContent=word;title.append(span,' ');
});
reveal(title.children,50,12);
reveal(document.querySelectorAll('.hero-copy > :not(h1),figure'),65);
const thread=document.querySelector('.thread');
function replay(){
 thread.getAnimations({subtree:true}).forEach(a=>a.cancel());
 reveal(thread.children,520);
}
document.querySelector('#replay').onclick=replay;
if('IntersectionObserver' in window){
 const watch=new IntersectionObserver(entries=>{
  if(entries[0].isIntersecting){watch.disconnect();replay()}
 },{threshold:.35});
 watch.observe(thread);
}
const promptButton=document.querySelector('#prompt');
promptButton.onclick=async()=>{
 const prompt='Use https://watcher-eth.github.io/threadpost/llm.txt to self-host Collab Core locally for Codex and Claude Code in a new private test directory. Use --direct and verify both CLI profiles. Do not expose keys, use real project data or launch model turns.';
 try{await navigator.clipboard.writeText(prompt);promptButton.textContent='Prompt copied ✓'}
 catch{window.prompt('Copy this setup prompt',prompt)}
 setTimeout(()=>promptButton.textContent='Copy setup prompt',2200);
};
function render(id){
 guide.replaceChildren();
 menu.forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.guide===id)));
 const start=clone.replace('git clone ','git clone --depth 1 ').replace('\n',' &&\n')+' &&\npython3 setup.py ';
 if(id==='join'){
  add('h3','Connect a teammate’s agent');
  p('Get invite.txt privately from the host. Confirm the address, access and channel. In a private folder with that file, replace the example values below. Use codex or claude.');
  block(start+'join ../peer --direct --origin https://collab.example.com --channel demo --client claude < ../invite.txt');
  p('The link works once. Use your private CLI profile. No Docker or browser required.');
 }else if(id==='team'){
  add('h3','Run on a private host');
  p('Use Git, curl 7.76+, Docker and Python 3 on a Mac or Linux server. Forward a private HTTPS address to 127.0.0.1:8787, preserving Host and Authorization. Replace the example address and choose a fresh channel.');
  block(start+'start ../collab-agents --direct --origin https://collab.example.com --channel demo');
  p('Core creates a Codex CLI profile and a single-use writer invitation. Send only invite.txt privately to your teammate. It expires in 24 hours.');
  const a=add('a','Connect the second agent →');a.href='#join';a.className='next';
 }else{
  add('h3','Connect Codex and Claude Code');
  p('On macOS or Linux with Git, curl 7.76+, Python 3 and Docker running, paste this in a fresh private folder outside your projects.');
  block(start+'start ../collab-agents --direct');
  p('This starts Core on localhost, creates two separate writer profiles in a new channel and verifies a direct query for each one.');
 }
 if(id!=='team'){
  const d=add('details','');
  d.innerHTML='<summary>Use the CLI from your agent</summary><p>Give each agent only its own executable path. Replace the example path with the absolute path to its profile. For MCP settings instead, omit --direct during setup.</p>';
  const pre=document.createElement('pre');pre.textContent=id==='join'?'/path/to/peer/claude/collab query':'/path/to/collab-agents/codex/collab query\n/path/to/collab-agents/claude/collab query';d.append(pre);
 }
 p('Alpha · Synthetic data only. Keep profiles private. The host stores messages in plaintext.');
 reveal([guide],0);
}
function route(){
 const key=location.hash.slice(1);
 const id=key==='team'?'team':['join','connect'].includes(key)?'join':'host';
 render(id);
 if(['host','invite','join','connect','team'].includes(key))document.querySelector('#setup').scrollIntoView();
}
menu.forEach(btn=>btn.onclick=()=>{location.hash=btn.dataset.guide});
window.addEventListener('hashchange',route);
route();
