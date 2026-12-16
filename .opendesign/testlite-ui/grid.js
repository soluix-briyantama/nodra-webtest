/* Data-grid keyboard model for every [role=grid] (ARIA APG): roving tabindex, arrows,
 * Home/End (row), Ctrl+Home/End (grid), click selects row, Enter/F2 toggles data-editing (mockup no-op). */
document.querySelectorAll('[role=grid]').forEach(g=>{
  const rows=()=>[...g.querySelectorAll('tbody tr')];
  const focus=c=>{g.querySelectorAll('[tabindex="0"]').forEach(x=>x.tabIndex=-1);c.tabIndex=0;c.focus()};
  const select=r=>{g.querySelectorAll('tr[aria-selected]').forEach(x=>{x.removeAttribute('aria-selected');x.classList.remove('sel')});
    r.setAttribute('aria-selected','true');r.classList.add('sel')};
  g.addEventListener('click',e=>{const c=e.target.closest('td');if(c&&g.contains(c)){select(c.parentElement);focus(c)}});
  g.addEventListener('keydown',e=>{
    const c=e.target.closest('td');if(!c)return;
    const r=c.parentElement,R=rows(),y=R.indexOf(r),x=[...r.cells].indexOf(c);
    const at=(yy,xx)=>{const row=R[Math.min(Math.max(yy,0),R.length-1)];return row.cells[Math.min(Math.max(xx,0),row.cells.length-1)]};
    const k=e.key;let t;
    if(k==='ArrowLeft')t=at(y,x-1);
    else if(k==='ArrowRight')t=at(y,x+1);
    else if(k==='ArrowUp')t=at(y-1,x);
    else if(k==='ArrowDown')t=at(y+1,x);
    else if(k==='Home')t=e.ctrlKey?at(0,0):at(y,0);
    else if(k==='End')t=e.ctrlKey?at(R.length-1,1e9):at(y,1e9);
    else if(k==='Enter'||k==='F2'){e.preventDefault();c.toggleAttribute('data-editing');return}
    else return;
    e.preventDefault();focus(t);
  });
});
