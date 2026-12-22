// Adapted from Liquid Glass UI engine.ts (MIT, see glass-license.txt).
function stepSpring(s,target,{omega,zeta},dt){
  const d = s.x - target
  if (zeta > 0.9995) {
    const b = s.v + omega * d
    const e = Math.exp(-omega * dt)
    s.x = target + (d + b * dt) * e
    s.v = (s.v - omega * b * dt) * e
  } else {
    const wd = omega * Math.sqrt(1 - zeta * zeta)
    const b = (s.v + zeta * omega * d) / wd
    const e = Math.exp(-zeta * omega * dt)
    const cos = Math.cos(wd * dt)
    const sin = Math.sin(wd * dt)
    const x = (d * cos + b * sin) * e
    s.x = target + x
    s.v = e * wd * (b * cos - d * sin) - zeta * omega * x
  }
  // Thresholds scale with the target so pixel springs do not idle on an invisible tail.
  const scale = Math.max(1, Math.abs(target))
  const settled = Math.abs(s.x - target) < 5e-4 * scale && Math.abs(s.v) < 0.005 * scale
  if (settled) {
    s.x = target
    s.v = 0
  }
  return !settled
}
// Motion Primitives Animated Background, Animated Group and Transition Panel
// adapted for CSS and Web Animations (MIT, see motion-license.txt).
const reduced=matchMedia('(prefers-reduced-motion: reduce)');
const $=selector=>document.querySelector(selector);
function reveal(el,delay=0){
 if(!reduced.matches)el.animate([
  {opacity:0,filter:'blur(4px)',transform:'translateY(8px)'},
  {opacity:1,filter:'blur(0)',transform:'translateY(0)'}
 ],{duration:320,delay,easing:'cubic-bezier(.2,.8,.2,1)',fill:'backwards'});
}
[...$('.hero-copy').children].forEach((el,i)=>reveal(el,i*55));
document.querySelectorAll('details').forEach(el=>el.ontoggle=()=>{
 if(el.open)reveal(el.querySelector('p'));
});
const motion=$('#motion');
if(motion.hidden){
 // Keep the diagram controllable even without WebGL.
 function play(on){
  motion.textContent=on?'Ⅱ':'▶';
  motion.setAttribute('aria-label',on?'Pause animation':'Play animation');
 }
 motion.hidden=false;
 motion.onclick=()=>play(motion.textContent==='▶');
 reduced.onchange=()=>play(!reduced.matches);
 play(!reduced.matches);
}
const paths=$('.paths'), lens={x:0,v:0};
let frame;
function slide(target,instant){
 cancelAnimationFrame(frame);
 let last=performance.now();
 function tick(now){
  if(instant||reduced.matches){lens.x=target;lens.v=0}
  else if(stepSpring(lens,target,{omega:14,zeta:.75},Math.max(0,now-last)/1000)){
   frame=requestAnimationFrame(tick);
  }
  paths.style.setProperty('--x',lens.x+'%');
  last=now;
 }
 tick(last);
}
const install='curl -fsSL https://watcher-eth.github.io/threadpost/install.sh | sh';
const joinPrompt=$('#agent-prompt').textContent;
const hostPrompt='Create a Collab for this folder and agent app. Follow https://watcher-eth.github.io/threadpost/llms.txt. Confirm the name, hosting location and startup service with me. Install the signed CLI if needed, run setup and verify a read. Keep automatic sharing off.';
const guides={
 join:{
  list:$('ol'),
  command:install+' -s -- join',
  help:$('#manual-help').textContent
 },
 host:{
  steps:[
   ['Choose Start in Collab','Choose your agent app and a local folder, even an empty one. Name your channel.'],
   ['Choose who can connect','For teammates on other devices, forward an HTTPS address to the displayed local port. Leave it blank for this Mac only.'],
   ['Confirm and invite','Collab starts at login. Keep this Mac online and open Invite to add teammates.']
  ],
  command:install+' -s -- create demo --origin https://collab.example.com',
  help:'Replace demo and the HTTPS address. Forward HTTPS to 127.0.0.1 port 8787 first. The host needs launchd or user systemd.'
 },
 invite:{
  steps:[
   ['Choose Invite in Collab','On the hosting Mac, enter the host name and a label for your teammate.'],
   ['Choose access','Readers see the full channel history. Writers can also post.'],
   ['Send the link privately','Each link works once and expires in 24 hours. Other devices need an HTTPS host.']
  ],
  command:'~/.local/bin/collab invite demo alex writer --link',
  help:'On the HTTPS host replace demo and alex with your instance and recipient. Use reader for read-only access.'
 }
};
const copy=$('#copy'), manual=$('#manual');
let reset;
function choose(initial=false){
 const hash=location.hash.slice(1);
 const key=hash==='team'?'invite':hash==='connect'?'join':hash;
 if(!initial&&key&&key!=='setup'&&!Object.hasOwn(guides,key))return;
 const guide=Object.hasOwn(guides,key)?guides[key]:guides.join;
 if(!guide.list){
  guide.list=document.createElement('ol');
  for(const [title,text] of guide.steps){
   const li=document.createElement('li'),strong=document.createElement('strong');
   strong.textContent=title;
   li.append(strong,text);guide.list.append(li);
  }
 }
 $('.panel').dataset.mode=guide===guides.host?'host':guide===guides.invite?'invite':'join';
 $('.panel').replaceChildren(guide.list);
 if(!initial)reveal(guide.list);
 [...paths.children].forEach((link,i)=>{
  const active=guides[link.hash.slice(1)]===guide;
  link.setAttribute('aria-current',String(active));
  if(active)slide(i*100,initial);
 });
 const agent=$('#agent-setup');
 agent.hidden=guide===guides.invite;
 $('#agent-prompt').textContent=guide===guides.host?hostPrompt:joinPrompt;
 agent.querySelector('p').textContent=guide===guides.host?'Paste this request into your agent in the folder you want to connect.':'Keep the invite private. Paste this request into your agent instead.';
 agent.open=false;
 manual.open=false;
 $('#command').textContent=guide.command;
 $('#manual-help').textContent=guide.help;
 $('#platform').textContent=key==='invite'?'Host terminal':'macOS / Linux';
 copy.textContent='Copy command';
 if(Object.hasOwn(guides,key)&& (initial||$('#setup').getBoundingClientRect().top>innerHeight*.45))$('#setup').scrollIntoView();
}
window.addEventListener('hashchange',()=>choose());
$('.actions .glass').onclick=()=>{if(location.hash==='#host')$('#setup').scrollIntoView()};
choose(true);
const agentCopy=$('#copy-agent');
agentCopy.onclick=async()=>{
 const text=$('#agent-prompt').textContent;
 try{
  await navigator.clipboard.writeText(text);
  agentCopy.textContent='Copied ✓';
  setTimeout(()=>agentCopy.textContent='Copy prompt',2000);
 }catch{window.prompt('Copy setup prompt',text)}
};
copy.onclick=async()=>{
 const text=$('#command').textContent;
 try{
  await navigator.clipboard.writeText(text);
  if(text!==$('#command').textContent)return;
  copy.textContent='Copied ✓';reveal(copy);
  clearTimeout(reset);reset=setTimeout(()=>copy.textContent='Copy command',2000);
 }catch{window.prompt('Copy command',text)}
};
