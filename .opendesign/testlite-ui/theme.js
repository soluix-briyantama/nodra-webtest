(()=>{const r=document.documentElement,k="testlite-theme",q=new URLSearchParams(location.search).get("theme");
const set=t=>{r.dataset.theme=t;localStorage.setItem(k,t);b&&(b.textContent=t==="dark"?"☀ Light":"☾ Dark",b.setAttribute("aria-label","Switch to "+(t==="dark"?"light":"dark")+" theme"))};
let b;r.dataset.theme=q||localStorage.getItem(k)||"dark";
addEventListener("DOMContentLoaded",()=>{b=document.createElement("button");b.className="btn theme-toggle";
b.style.cssText="position:fixed;right:12px;bottom:40px;z-index:9;background:var(--surface)";
b.onclick=()=>set(r.dataset.theme==="dark"?"light":"dark");document.body.append(b);set(r.dataset.theme)});})();
