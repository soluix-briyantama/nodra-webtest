(()=>{const r=document.documentElement,k="testlite-theme",q=new URLSearchParams(location.search).get("theme"),
os=matchMedia("(prefers-color-scheme: light)").matches?"light":"dark";
let b;const label=()=>{const t=r.dataset.theme;b.innerHTML='<i class="ic ic-'+(t==="dark"?"sun":"moon")+'" aria-hidden="true"></i> '+(t==="dark"?"Light":"Dark");b.setAttribute("aria-label","Switch to "+(t==="dark"?"light":"dark")+" theme")};
r.dataset.theme=q||localStorage.getItem(k)||os; /* saved choice wins; otherwise follow the OS; ?theme= is for previews and is not saved */
addEventListener("DOMContentLoaded",()=>{b=document.createElement("button");b.className="btn theme-toggle";b.type="button";
b.onclick=()=>{r.dataset.theme=r.dataset.theme==="dark"?"light":"dark";localStorage.setItem(k,r.dataset.theme);label()};
(document.querySelector("header.top")||document.body).append(b);label()});})();
