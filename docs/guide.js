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
const guides={
 join:{list:$('ol')},
 host:{steps:[
  ['Choose Create','Name your Collab. Choose an app and a dedicated, local folder. An empty folder works.'],
  ['Start on this Mac','Leave HTTPS blank for local testing. Collab runs at login. Other devices need a reachable HTTPS gateway.'],
  ['Connect your team','Confirm access and choose Copy invite. Keep the host Mac online.']
 ]},
 invite:{steps:[
  ['Choose Invite','On the hosting Mac, select your channel. You can also invite directly after creation.'],
  ['Choose access','Readers see the full history. Choose Read and post for a teammate who will reply.'],
  ['Copy and send privately','Each link works once within 24 hours. Send a separate invitation to each teammate.']
 ]}
};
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
 if(Object.hasOwn(guides,key)&& (initial||$('#setup').getBoundingClientRect().top>innerHeight*.45))$('#setup').scrollIntoView();
}
window.addEventListener('hashchange',()=>choose());
$('.actions .glass').onclick=()=>{if(location.hash==='#host')$('#setup').scrollIntoView()};
choose(true);
