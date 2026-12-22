// Keep the answer key in this tab. The clipboard only receives one role's task.
const pick=items=>items[Math.floor(Math.random()*items.length)];
const clock=minutes=>[Math.floor(minutes/60),minutes%60].map(n=>String(n).padStart(2,'0')).join(':');
const start=pick([540,570,600,630,660,780,810,840,870,900]);
const early=pick([15,20,25,30,40]);
const guests=16+Math.floor(Math.random()*14);
const seats=pick([30,32,36,40]);
const facts={
 event:'Studio '+(100+Math.floor(Math.random()*900)),
 room:'Room '+pick(['Linden','Juniper','Ash','Birch','Rowan','Willow','Maple','Cedar']),
 start:clock(start),doors:clock(start-early),early,guests,seats,spare:seats-guests
};
for(const el of document.querySelectorAll('[data-fact]')) el.textContent=facts[el.dataset.fact];
for(const card of document.querySelectorAll('#exchange .task')){
 const button=document.createElement('button');
 button.textContent='Copy task';
 button.onclick=async()=>{
  const text=card.querySelector('p').textContent;
  try {
   await navigator.clipboard.writeText(text);
   button.textContent='Copied ✓';
   setTimeout(()=>button.textContent='Copy task',1600);
  } catch {
   window.prompt('Copy this test prompt',text);
  }
 };
 card.querySelector('h3').append(button);
}
