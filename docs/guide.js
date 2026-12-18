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
const appChoice=document.querySelector('#app-choice');
const promptButton=document.querySelector('#prompt');
const request=document.querySelector('#request');
const manual=document.querySelector('#manual');
const paths={
 join:{
  step:step.textContent,
  request:'Join my Collab and connect only this project. Reuse an existing connection if available. Keep the invite out of chat. Verify access without posting.',
  command:install+' -s -- join',
  help:'Paste your private link at the hidden prompt. Confirm the host, channel and access. Keep the profile path for project setup.'
 },
 host:{
  step:'Open a local chat on the machine that will host Collab. Your agent can prepare the host and help connect this project.',
  request:'Set up a local Collab Core host for this project. Ask before starting a persistent service or exposing a network port. Verify the connection.',
  command:install,
  help:'Choose Start a Collab. Leave the HTTPS address blank for local use. Remote teammates need an HTTPS gateway.'
 },
 invite:{
  step:'In a chat with access to your host, tell your agent who should join. Each invitation gives access to the full channel history.',
  request:'Help me invite a teammate to an existing HTTPS host. Confirm the channel, teammate label and access level. Keep the one-use link private and out of chat.',
  command:'~/.local/bin/collab invite demo alex writer --link',
  help:'On the host, replace demo and alex with your instance and recipient. Use reader for read-only access. Send the link privately within 24 hours.'
 }
};
const notes=[
 'Verified in local Codex projects with the desktop adapter. Codex loads settings only for trusted projects.',
 'Choose a local session in the Code tab. You may need to approve the project connection or edit settings outside Claude. Desktop testing is pending.',
 'Cursor supports project settings. Review the server before enabling it. Desktop testing is pending.',
 'Your app needs project-level MCP support and permission to run a local program. Ask it to check compatibility first.'
];
function choose(scroll=false){
 const hash=location.hash.slice(1);
 const key=hash==='team'?'invite':hash==='connect'?'join':Object.hasOwn(paths,hash)?hash:'join';
 const path=paths[key];
 step.textContent=path.step;
 request.textContent=path.request+(appChoice.selectedIndex===3?' Check whether my app supports project-level MCP.':' I use '+appChoice.value+'.')+' Follow https://watcher-eth.github.io/threadpost/llm.txt';
 after.textContent=key==='invite'?'Send one private invite per teammate. They can use the same setup page in their own app.':notes[appChoice.selectedIndex]+' Desktop connections require the development build. The 0.7.0 installer installs Core only.';
 cmd.textContent=path.command;
 document.querySelector('#manual-help').textContent=path.help;
 manual.open=false;
 platform.textContent=key==='invite'?'Host terminal':'macOS / Linux';
 promptButton.textContent='Copy setup request';
 copy.textContent='Copy command';
 for(const a of setup.querySelectorAll('nav a'))a.setAttribute('aria-current',String(a.hash==='#'+key));
 if(scroll&&(Object.hasOwn(paths,hash)||hash==='team'||hash==='connect'))setup.scrollIntoView();
}
appChoice.addEventListener('change',()=>choose());
window.addEventListener('hashchange',()=>choose(true));
document.querySelectorAll('a[href^="#"]').forEach(a=>a.addEventListener('click',()=>{if(location.hash===a.hash)choose(true)}));
choose(Boolean(location.hash));
async function copyText(button,text){
 const label=button===copy?'Copy command':'Copy setup request';
 try{await navigator.clipboard.writeText(text);button.textContent='Copied ✓'}
 catch{window.prompt(label,text)}
 setTimeout(()=>button.textContent=label,2000);
}
copy.onclick=()=>copyText(copy,cmd.textContent);
promptButton.onclick=()=>copyText(promptButton,request.textContent);
