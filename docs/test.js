for(const card of document.querySelectorAll('#exchange article')){
 const button=document.createElement('button');
 button.textContent='Copy prompt';
 button.onclick=async()=>{
  const text=card.querySelector('p').textContent;
  try {
   await navigator.clipboard.writeText(text);
   button.textContent='Copied ✓';
   setTimeout(()=>button.textContent='Copy prompt',1600);
  } catch {
   window.prompt('Copy this test prompt',text);
  }
 };
 card.querySelector('h3').append(button);
}
