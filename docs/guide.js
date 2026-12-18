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
const paths={
 host:[step.innerHTML,cmd.textContent,after.innerHTML],
 join:['Run this on your machine. Paste the private link at the hidden prompt, then confirm the host, channel and access level.',cmd.textContent+' -s -- join','Save the printed CLI path for your shared threads. If v0.7.0 is installed, run <code>~/.local/bin/collab join</code> directly.'],
 invite:['On an HTTPS host, replace <b>demo</b> with your instance and <b>alex</b> with a label for the recipient. Choose <code>reader</code> for read-only access.','~/.local/bin/collab invite demo alex writer --link','Send the link privately. It grants full history once and expires in 24 hours. Use <code>--agent</code> instead of <code>--link</code> for a ready-to-send prompt. <a href="https://github.com/Watcher-eth/threadpost#one-link-invites">HTTPS setup ↗</a>']
};
const prompts={
 host:'Set up a local Collab Core host and verify both private CLI profiles. Ask before starting a persistent service. Do not import files or chats.',
 join:'Join my Collab. Use the private invite only through secure stdin. If that is unavailable, show me the terminal join command. Verify a read without posting or importing any files.',
 invite:'Help me invite a teammate to an existing HTTPS host. Confirm the channel and reader or writer access. Keep the link in a private file and never print it in chat.'
};
const promptButton=document.querySelector('#prompt');
let selected='host';
function choose(){
 const hash=location.hash.slice(1);
 const key=hash==='team'?'invite':hash==='connect'?'join':hash;
 if(!Object.hasOwn(paths,key))return;
 selected=key;
 promptButton.textContent='Copy agent prompt';
 [step.innerHTML,cmd.textContent,after.innerHTML]=paths[key];
 platform.textContent=key==='invite'?'Host terminal':'macOS / Linux';
 copy.textContent='Copy command';
 for(const a of setup.querySelectorAll('nav a'))a.setAttribute('aria-current',String(a.hash==='#'+key));
 setup.scrollIntoView();
}
window.addEventListener('hashchange',choose);
document.querySelectorAll('a[href^="#"]').forEach(a=>a.addEventListener('click',()=>{if(location.hash===a.hash)choose()}));
choose();
async function copyText(button,text){
 const label=button===copy?'Copy command':'Copy agent prompt';
 try{await navigator.clipboard.writeText(text);button.textContent='Copied ✓'}
 catch{window.prompt(label,text)}
 setTimeout(()=>button.textContent=label,2000);
}
copy.onclick=()=>copyText(copy,cmd.textContent);
promptButton.onclick=()=>copyText(promptButton,prompts[selected]+' Follow https://watcher-eth.github.io/threadpost/llm.txt and keep credentials private.');
