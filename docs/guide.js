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
 const prompt='Use https://watcher-eth.github.io/threadpost/llm.txt to self-host Collab Core locally for Codex and Claude Code in a new private test directory. Use the native CLI and verify both CLI profiles. Do not expose keys, use real project data or launch model turns.';
 try{await navigator.clipboard.writeText(prompt);promptButton.textContent='Prompt copied ✓'}
 catch{window.prompt('Copy this setup prompt',prompt)}
 setTimeout(()=>promptButton.textContent='Copy setup prompt',2200);
};

const copy=document.querySelector('#copy');
copy.onclick=async()=>{
 const command=document.querySelector('#command').textContent;
 try{await navigator.clipboard.writeText(command);copy.textContent='Copied ✓'}
 catch{window.prompt('Copy the install command',command)}
 setTimeout(()=>copy.textContent='Copy command',2200);
};
if(['#host','#team','#invite','#join','#connect'].includes(location.hash))location.replace('#setup');
