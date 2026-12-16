/* Modal helper for mockups: focus first field, trap Tab, Esc/Cancel/Save close, trigger re-opens. */
(()=>{
  const scrim=document.getElementById('save-scrim'),trigger=document.getElementById('open-save');
  if(!scrim||!trigger)return;
  const shell=document.querySelectorAll('body.app>header,body.app>nav,body.app>main,body.app>aside,body.app>footer');
  const tabbables=()=>[...scrim.querySelectorAll('button,input,select,textarea,[href],[tabindex]:not([tabindex="-1"])')].filter(e=>!e.disabled);
  const setOpen=open=>{
    scrim.hidden=!open;
    shell.forEach(e=>{e.inert=open;open?e.setAttribute('aria-hidden','true'):e.removeAttribute('aria-hidden')});
    if(open)scrim.querySelector('input').focus();else trigger.focus();
  };
  trigger.addEventListener('click',()=>setOpen(true));
  scrim.addEventListener('click',e=>{if(e.target.closest('[data-close]'))setOpen(false)});
  document.addEventListener('keydown',e=>{
    if(scrim.hidden)return;
    if(e.key==='Escape'){e.preventDefault();setOpen(false)}
    else if(e.key==='Tab'){
      const t=tabbables(),a=document.activeElement;
      if(e.shiftKey&&a===t[0]){e.preventDefault();t[t.length-1].focus()}
      else if(!e.shiftKey&&a===t[t.length-1]){e.preventDefault();t[0].focus()}
      else if(!scrim.contains(a)){e.preventDefault();t[0].focus()}
    }
  });
  setOpen(true);
})();
