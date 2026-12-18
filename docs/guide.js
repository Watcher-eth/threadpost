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
const setup=document.querySelector('#setup');
const cmd=document.querySelector('#command');
const copy=document.querySelector('#copy');
const step=document.querySelector('#step');
const after=document.querySelector('#after');
const platform=document.querySelector('#platform');
const install='curl -fsSL https://watcher-eth.github.io/threadpost/install.sh | sh';
const manual=document.querySelector('#manual');
const paths={
 join:{
  step:step.textContent,
  after:'Open a fresh chat in the trusted project. In Cursor, open Customize → MCPs → collab and enable this project. Claude Code support is experimental.',
  command:install+' -s -- join',
  help:'Paste your private link at the hidden prompt. Keep it out of chat.'
 },
 host:{
  step:'Open Collab → Start. Choose your app and Git project, name the channel and confirm. Collab runs at login.',
  after:'Leave the address blank for this Mac only. To work across machines, use an existing HTTPS gateway forwarding to the displayed loopback port.',
  command:install+' -s -- create demo --origin https://collab.example.com',
  help:'On the host, replace demo and the HTTPS address. Forward HTTPS to loopback port 8787 first. The host needs launchd or user systemd.'
 },
 invite:{
  step:'Open Collab → Invite on the hosting Mac. Enter the host name and a teammate label. Choose Reader or Writer to copy a private link.',
  after:'Send one link per teammate. Each expires in 24 hours and grants full channel history. Local-only links work on the host Mac.',
  command:'~/.local/bin/collab invite demo alex writer --link',
  help:'On your HTTPS host replace demo and alex with your instance and recipient. Use reader for read-only access.'
 }
};
function choose(scroll=false){
 const hash=location.hash.slice(1);
 const key=hash==='team'?'invite':hash==='connect'?'join':Object.hasOwn(paths,hash)?hash:'join';
 const path=paths[key];
 step.textContent=path.step;
 after.textContent=path.after;
 cmd.textContent=path.command;
 document.querySelector('#manual-help').textContent=path.help;
 manual.open=false;
 platform.textContent=key==='invite'?'Host terminal':'macOS / Linux';
 copy.textContent='Copy command';
 for(const a of setup.querySelectorAll('nav a'))a.setAttribute('aria-current',String(a.hash==='#'+key));
 if(scroll&&(Object.hasOwn(paths,hash)||hash==='team'||hash==='connect'))setup.scrollIntoView();
}
window.addEventListener('hashchange',()=>choose(true));
document.querySelectorAll('a[href^="#"]').forEach(a=>a.addEventListener('click',()=>{if(location.hash===a.hash)choose(true)}));
choose(Boolean(location.hash));
async function copyText(button,text){
 const label='Copy command';
 try{await navigator.clipboard.writeText(text);button.textContent='Copied ✓'}
 catch{window.prompt(label,text)}
 setTimeout(()=>button.textContent=label,2000);
}
copy.onclick=()=>copyText(copy,cmd.textContent);
