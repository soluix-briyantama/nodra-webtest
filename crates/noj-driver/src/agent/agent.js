(() => {
  const prev = globalThis.__tl;
  // The agent is injected by the new-document script and again by the driver's bootstrap, and a
  // second init would replace the element-id map under references already handed out (Detached).
  if (prev && prev.query) return;
  const config = prev && prev.config ? prev.config : { testIdAttribute: 'data-testid' };
  const ids = new Map();
  let seq = 0;
  const SNIPPET_MAX = 2000;
  const VALUE_MAX = 262144;
  // ponytail: values over 256 KiB are cut and end in an ellipsis, so equality on them cannot pass
  const cap = (v) => (typeof v === 'string' && v.length > VALUE_MAX ? v.slice(0, VALUE_MAX) + '\u2026' : v);

  const norm = (s) => (s || '').replace(/\s+/g, ' ').trim();
  const matches = (hay, needle, exact) => {
    const h = norm(hay);
    const n = norm(needle);
    return exact ? h === n : h.toLowerCase().includes(n.toLowerCase());
  };
  const register = (el) => {
    for (const [k, v] of ids) if (v === el) return k;
    const id = 'e' + ++seq;
    ids.set(id, el);
    return id;
  };
  const get = (id) => {
    const el = ids.get(id);
    return el && el.isConnected ? el : null;
  };
  const DETACHED = { error: 'detached' };

  // All elements in document order, descending into open shadow roots.
  const allElements = () => {
    const out = [];
    const walk = (root) => {
      for (const el of root.querySelectorAll('*')) {
        out.push(el);
        if (el.shadowRoot) walk(el.shadowRoot);
      }
    };
    walk(document);
    return out;
  };
  const roots = () => {
    const out = [document];
    for (const el of allElements()) if (el.shadowRoot) out.push(el.shadowRoot);
    return out;
  };

  const IMPLICIT = {
    button: 'button', a: 'link', select: 'combobox', textarea: 'textbox', img: 'img',
    ul: 'list', ol: 'list', li: 'listitem', nav: 'navigation', main: 'main', table: 'table',
    h1: 'heading', h2: 'heading', h3: 'heading', h4: 'heading', h5: 'heading', h6: 'heading',
  };
  const INPUT_ROLE = {
    button: 'button', submit: 'button', reset: 'button', image: 'button', checkbox: 'checkbox',
    radio: 'radio', range: 'slider', number: 'spinbutton', search: 'searchbox',
    text: 'textbox', email: 'textbox', tel: 'textbox', url: 'textbox', password: 'textbox',
  };
  const roleOf = (el) => {
    const explicit = el.getAttribute('role');
    if (explicit) return explicit.split(/\s+/)[0];
    const tag = el.localName;
    if (tag === 'a') return el.hasAttribute('href') ? 'link' : null;
    if (tag === 'input') return INPUT_ROLE[(el.getAttribute('type') || 'text').toLowerCase()] || null;
    return IMPLICIT[tag] || null;
  };
  // ponytail: simplified accessible name, not accname 1.2; E06 hardens
  const nameOf = (el) => {
    const al = el.getAttribute('aria-label');
    if (al) return norm(al);
    const lb = el.getAttribute('aria-labelledby');
    if (lb) {
      const t = lb.split(/\s+/).map((i) => el.getRootNode().getElementById?.(i)?.textContent || '').join(' ');
      if (norm(t)) return norm(t);
    }
    if (el.labels && el.labels.length) return norm(Array.from(el.labels).map((l) => l.textContent).join(' '));
    const alt = el.getAttribute('alt');
    if (alt) return norm(alt);
    const title = el.getAttribute('title');
    // A typed value is never a name: it changes per keystroke and may be a secret.
    const own = norm(el.localName === 'input' ? (/^(button|submit|reset)$/i.test(el.type) ? el.value : '')
      : el.localName === 'textarea' ? '' : el.textContent);
    return own || norm(title);
  };

  const controlsForLabel = (text, exact) => {
    const out = new Set();
    for (const el of allElements()) {
      const al = el.getAttribute('aria-label');
      if (al && matches(al, text, exact)) out.add(el);
      if (el.localName === 'label' && matches(el.textContent, text, exact)) {
        const c = el.control;
        if (c) out.add(c);
      }
      const lb = el.getAttribute('aria-labelledby');
      if (lb) {
        const t = lb.split(/\s+/).map((i) => el.getRootNode().getElementById?.(i)?.textContent || '').join(' ');
        if (t && matches(t, text, exact)) out.add(el);
      }
    }
    return Array.from(out);
  };

  const SKIP_TEXT = new Set(['script', 'style', 'head', 'title', 'meta', 'link', 'noscript', 'template']);
  const findAll = (loc) => {
    const exact = loc.exact === true;
    switch (loc.kind) {
      case 'testid': {
        const attr = config.testIdAttribute || 'data-testid';
        return allElements().filter((el) => el.getAttribute(attr) === String(loc.value));
      }
      case 'role':
        return allElements().filter(
          (el) => roleOf(el) === loc.role && (loc.name == null || matches(nameOf(el), loc.name, exact)),
        );
      case 'label':
        return controlsForLabel(String(loc.value), exact);
      case 'placeholder':
        return allElements().filter((el) => el.hasAttribute('placeholder') && matches(el.getAttribute('placeholder'), String(loc.value), exact));
      case 'text': {
        const hit = allElements().filter(
          (el) => !SKIP_TEXT.has(el.localName) && matches(el.textContent, String(loc.value), exact),
        );
        // deepest only: drop elements that contain another hit
        const set = new Set(hit);
        return hit.filter((el) => !Array.from(el.querySelectorAll('*')).some((c) => set.has(c)) &&
          !(el.shadowRoot && Array.from(el.shadowRoot.querySelectorAll('*')).some((c) => set.has(c))));
      }
      case 'css': {
        const out = [];
        for (const r of roots()) out.push(...r.querySelectorAll(String(loc.value ?? loc.selector)));
        return out;
      }
      case 'xpath': {
        // light DOM only
        const snap = document.evaluate(String(loc.value ?? loc.expression), document, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
        const out = [];
        for (let i = 0; i < snap.snapshotLength; i++) {
          const n = snap.snapshotItem(i);
          if (n.nodeType === 1) out.push(n);
        }
        return out;
      }
      case 'near': {
        const anchorLoc = loc.anchor;
        const targetLoc = loc.target;
        if (!anchorLoc || !targetLoc) return [];
        const anchors = findAll(anchorLoc);
        if (!anchors.length) return [];
        const ar = anchors[0].getBoundingClientRect();
        const ax = ar.x + ar.width / 2;
        const ay = ar.y + ar.height / 2;
        const maxDist = typeof loc.maxDistancePx === 'number' ? loc.maxDistancePx : 150;
        const scored = [];
        for (const el of findAll(targetLoc)) {
          if (el === anchors[0]) continue;
          const r = el.getBoundingClientRect();
          const dist = Math.hypot((r.x + r.width / 2) - ax, (r.y + r.height / 2) - ay);
          if (dist <= maxDist) scored.push([dist, el]);
        }
        scored.sort((a, b) => a[0] - b[0]);
        return scored.map((x) => x[1]);
      }
      default:
        throw new Error('unsupported locator kind: ' + loc.kind);
    }
  };

  const query = (loc) => {
    try {
      const found = findAll(loc);
      return { count: found.length, id: found.length ? register(found[0]) : null };
    } catch (e) {
      return { error: String((e && e.message) || e) };
    }
  };

  const box = (el) => {
    const r = el.getBoundingClientRect();
    return [r.x, r.y, r.width, r.height].join(',');
  };
  const isVisible = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) return false;
    const s = getComputedStyle(el);
    return s.visibility !== 'hidden' && s.display !== 'none';
  };
  const isEnabled = (el) => {
    if (el.matches && el.matches(':disabled')) return false;
    return el.getAttribute('aria-disabled') !== 'true';
  };
  const frame = () => new Promise((r) => requestAnimationFrame(() => r()));
  // rAF is throttled in background tabs, so a timer bounds each wait.
  const nextFrame = () => Promise.race([frame(), new Promise((r) => setTimeout(r, 50))]);

  const waitActionable = async (id, need, timeoutMs) => {
    const end = performance.now() + timeoutMs;
    let reason = 'not visible';
    let last = null;
    let same = 0;
    for (;;) {
      const el = get(id);
      if (!el) return DETACHED;
      if (need && need.visible && !isVisible(el)) { reason = 'not visible'; same = 0; last = null; }
      else if (need && need.enabled && !isEnabled(el)) { reason = 'not enabled'; same = 0; last = null; }
      else {
        const b = box(el);
        same = b === last ? same + 1 : 0;
        last = b;
        reason = 'moving';
        if (same >= 1) return { ok: true };
      }
      if (performance.now() >= end) return { ok: false, reason };
      await nextFrame();
    }
  };

  const withEl = (id, fn) => {
    const el = get(id);
    return el ? fn(el) : DETACHED;
  };

  const frameOffset = () => {
    let tx = 0, ty = 0;
    try {
      let w = window;
      while (w !== w.parent && w.frameElement) {
        const r = w.frameElement.getBoundingClientRect();
        tx += r.x; ty += r.y;
        w = w.parent;
      }
    } catch (_) { /* cross-origin parent: driver adds the frame offset */ }
    return [tx, ty];
  };

  const deepTop = (x, y) => {
    let el = document.elementFromPoint(x, y);
    while (el && el.shadowRoot) {
      const inner = el.shadowRoot.elementFromPoint(x, y);
      if (!inner || inner === el) break;
      el = inner;
    }
    return el;
  };
  const containsDeep = (outer, inner) => {
    for (let n = inner; n; n = n.parentNode || n.host) if (n === outer) return true;
    return false;
  };

  const nativeSet = (el, value) => {
    const proto = el.localName === 'textarea' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const d = Object.getOwnPropertyDescriptor(proto, 'value');
    if (d && d.set) d.set.call(el, value); else el.value = value;
  };
  const fire = (el, type) => el.dispatchEvent(new Event(type, { bubbles: true }));

  // Elements showing one of `secrets`: fields by value, otherwise the smallest element whose text
  // holds an occurrence.
  const holders = (secrets) => {
    const shows = (s) => secrets.some((v) => s.includes(v));
    const hits = new Set();
    for (const el of allElements()) {
      if (/^(input|textarea|select)$/.test(el.localName) && shows(String(el.value))) hits.add(el);
    }
    // Hits the smallest element whose text holds an occurrence, also one split across child tags.
    const count = (s) => secrets.reduce((n, v) => n + s.split(v).length - 1, 0);
    const visit = (el) => {
      const total = count(el.textContent || '');
      if (!total) return 0;
      let inner = 0;
      for (const child of el.children) inner += visit(child);
      if (total > inner) hits.add(el.closest('select') || el);
      return total;
    };
    for (const root of roots()) {
      let inner = 0;
      for (const child of root.children) inner += visit(child);
      if (root.host && count(root.textContent || '') > inner) hits.add(root.host);
    }
    return hits;
  };

  let masked = [];
  // Hides every element showing one of `values` for a screenshot; an empty list restores.
  const maskValues = (values) => {
    for (const [el, saved] of masked) for (const [prop, v, prio] of saved) el.style.setProperty(prop, v, prio);
    masked = [];
    const secrets = (values || []).filter(Boolean);
    if (!secrets.length) return { ok: true };
    for (const el of holders(secrets)) {
      if (!el.style) continue;
      masked.push([el, ['transition', 'opacity'].map((p) => [p, el.style.getPropertyValue(p), el.style.getPropertyPriority(p)])]);
      el.style.setProperty('transition', 'none', 'important');
      el.style.setProperty('opacity', '0', 'important');
    }
    return { ok: true };
  };

  // Advances every scroll container by most of a page so lazy or virtual lists render more rows.
  let scrollIdle = 0;
  const scrollStep = () => {
    const page = document.scrollingElement;
    const boxes = allElements().filter((el) => el !== page && el.scrollHeight > el.clientHeight + 1 &&
      /auto|scroll/.test(getComputedStyle(el).overflowY));
    if (page) boxes.unshift(page);
    let moved = false;
    for (const el of boxes) {
      const before = el.scrollTop;
      el.scrollTo({ top: before + Math.max(50, el.clientHeight * 0.8), behavior: 'instant' });
      if (el.scrollTop !== before) moved = true;
    }
    scrollIdle = moved ? 0 : scrollIdle + 1;
    // Stuck at the end for ~1s: the target may sit above where the search started, so wrap to the top.
    if (scrollIdle >= 10) {
      scrollIdle = 0;
      for (const el of boxes) el.scrollTo({ top: 0, behavior: 'instant' });
    }
    return { ok: true };
  };

  // Video: keeps secrets invisible for as long as the page lives. `filter` hides without changing
  // what visibility checks, clicks or assertions see.
  // ponytail: rescans the whole page on each change; only runs for video runs that use secrets.
  let guarded = [];
  const guard = () => {
    for (const el of holders(guarded)) if (el.style) el.style.setProperty('filter', 'opacity(0)', 'important');
  };
  const guardValues = (values) => {
    if (!guarded.length) {
      new MutationObserver(guard).observe(document, { subtree: true, childList: true, characterData: true });
      addEventListener('input', guard, true);
      // Shadow-root changes and values set from script raise neither of the above.
      setInterval(guard, 100);
    }
    guarded = [...new Set([...guarded, ...values.filter(Boolean)])];
    guard();
    return { ok: true };
  };

  globalThis.__tl = {
    config,
    scrollStep,
    maskValues,
    guardValues,
    query,
    waitActionable,
    describe: (id) => withEl(id, (el) => {
      const checkable = el.localName === 'input' && /^(checkbox|radio)$/i.test(el.type);
      const aria = el.getAttribute('aria-checked');
      return {
        visible: isVisible(el),
        enabled: isEnabled(el),
        checked: checkable ? el.checked : aria === 'true' ? true : aria === 'false' ? false : null,
        text: cap(el.innerText != null ? el.innerText : el.textContent || ''),
        value: 'value' in el && typeof el.value === 'string' ? cap(el.value) : null,
      };
    }),
    attribute: (id, name) => withEl(id, (el) => ({ value: cap(el.getAttribute(name)) })),
    domSnippet: (id) => withEl(id, (el) => ({ html: el.outerHTML.slice(0, SNIPPET_MAX) })),
    center: (id) => withEl(id, (el) => {
      el.scrollIntoView({ block: 'center', inline: 'center' });
      const r = el.getBoundingClientRect();
      const x = Math.min(Math.max(r.x + r.width / 2, 0), window.innerWidth - 1);
      const y = Math.min(Math.max(r.y + r.height / 2, 0), window.innerHeight - 1);
      const [ox, oy] = frameOffset();
      return { x, y, tx: x + ox, ty: y + oy };
    }),
    hitTest: (id, x, y) => withEl(id, (el) => {
      const top = deepTop(x, y);
      return { hit: !!top && containsDeep(el, top) };
    }),
    setChecked: (id, checked) => withEl(id, (el) => {
      if (el.localName === 'input' && /^(checkbox|radio)$/i.test(el.type)) {
        if (el.checked !== checked) el.click();
        return { ok: true };
      }
      const aria = el.getAttribute('aria-checked');
      if (/^(checkbox|switch|radio)$/.test(el.getAttribute('role') || '') && aria !== null) {
        if ((aria === 'true') !== checked) el.click();
        return { ok: true };
      }
      return { error: 'not checkable' };
    }),
    selectOption: (id, valueOrLabel) => withEl(id, (el) => {
      if (el.localName !== 'select') return { error: 'not a select' };
      const opts = Array.from(el.options);
      const o = opts.find((x) => x.value === valueOrLabel) || opts.find((x) => norm(x.label || x.text) === norm(valueOrLabel));
      if (!o) return { error: 'option not found' };
      el.value = o.value;
      fire(el, 'input');
      fire(el, 'change');
      return { ok: true };
    }),
    clear: (id) => withEl(id, (el) => {
      el.focus();
      if (el.localName === 'input' || el.localName === 'textarea') {
        nativeSet(el, '');
        fire(el, 'input');
        fire(el, 'change');
      } else if (el.isContentEditable) {
        el.textContent = '';
        fire(el, 'input');
      }
      return { ok: true };
    }),
    focus: (id) => withEl(id, (el) => { el.focus(); return { ok: true }; }),
    // Date/time inputs ignore inserted text: set the ISO value directly and report `filled`.
    focusForType: (id, text) => withEl(id, (el) => {
      el.focus();
      if (el.localName !== 'input' || !/^(date|time|datetime-local|month|week)$/.test(el.type)) return { filled: false };
      nativeSet(el, text);
      // The browser blanks a value it cannot parse.
      if (text && !el.value) return { error: `invalid value for input type=${el.type} (use ISO format): ${text}` };
      fire(el, 'input');
      fire(el, 'change');
      return { filled: true };
    }),
    candidates: (id) => withEl(id, (el) => ({ candidates: buildCandidates(el) })),
    highlight: (loc) => {
      try {
        const hits = findAll(loc);
        drawHighlights(hits);
        const samples = hits.slice(0, 5).map((el) => {
          const isPw = el.localName === 'input' && (el.getAttribute('type') || '').toLowerCase() === 'password';
          const txt = isPw ? '' : norm(el.innerText != null ? el.innerText : el.textContent || '').slice(0, 80);
          return `<${el.localName}>${txt ? ' ' + txt : ''}`;
        });
        return { count: hits.length, samples };
      } catch (e) {
        return { error: String(e && e.message || e) };
      }
    },
    highlightElement: (id) => withEl(id, (el) => { drawHighlights([el]); return { ok: true }; }),
    startPicker: () => { startPickerOverlay(); return { ok: true }; },
    stopPicker: () => { stopPickerOverlay(); return { ok: true }; },
    startRecording: () => { startRec(); return { ok: true }; },
    stopRecording: () => { stopRec(); return { ok: true }; },
    detectWidget: (id) => withEl(id, (el) => ({ hint: detectWidgetFor(el) })),
    widgetOp: (id, adapterId, op, args) => withEl(id, (el) => runWidgetOp(el, adapterId, op, args || {})),
    animationsFinished: (id) => withEl(id, (el) => checkAnimations(el)),
  };

  function cssEscapeIdent(s) {
    return typeof CSS !== 'undefined' && CSS.escape ? CSS.escape(s) : s.replace(/[^a-zA-Z0-9_-]/g, '\\$&');
  }

  function buildCssPath(el) {
    if (el.id) return '#' + cssEscapeIdent(el.id);
    const nameAttr = el.getAttribute('name');
    if (nameAttr && /^(input|select|textarea|button)$/.test(el.localName)) {
      return `${el.localName}[name="${nameAttr.replace(/"/g, '\\"')}"]`;
    }
    const parts = [];
    let cur = el;
    let depth = 0;
    while (cur && cur.nodeType === 1 && cur !== document.documentElement && depth < 5) {
      let seg = cur.localName;
      if (cur.id) {
        parts.unshift('#' + cssEscapeIdent(cur.id));
        break;
      }
      const cls = Array.from(cur.classList || []).filter((c) => c && !/^css-|^sc-|^svelte-|^ng-tns-/.test(c)).slice(0, 2);
      if (cls.length) seg += '.' + cls.map(cssEscapeIdent).join('.');
      else if (cur.parentElement) {
        const sibs = Array.from(cur.parentElement.children).filter((c) => c.localName === cur.localName);
        if (sibs.length > 1) seg += `:nth-of-type(${sibs.indexOf(cur) + 1})`;
      }
      parts.unshift(seg);
      cur = cur.parentElement;
      depth++;
    }
    return parts.join(' > ');
  }

  function buildXpath(el) {
    if (el.id) return `//*[@id="${el.id.replace(/"/g, '\\"')}"]`;
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1 && cur !== document) {
      let idx = 1;
      let sib = cur.previousElementSibling;
      while (sib) {
        if (sib.localName === cur.localName) idx++;
        sib = sib.previousElementSibling;
      }
      parts.unshift(`${cur.localName}[${idx}]`);
      cur = cur.parentElement;
    }
    return '/' + parts.join('/');
  }

  function buildCandidates(el) {
    const out = [];
    const seen = new Set();
    const push = (locator) => {
      const key = JSON.stringify(locator);
      if (seen.has(key)) return;
      seen.add(key);
      let matchCount = 0;
      try { matchCount = findAll(locator).length; } catch { matchCount = 0; }
      out.push({ locator, matchCount });
    };
    const tidAttr = config.testIdAttribute || 'data-testid';
    const tid = el.getAttribute(tidAttr);
    if (tid) push({ kind: 'testid', value: tid });

    const role = roleOf(el);
    const accName = nameOf(el);
    if (role && accName) push({ kind: 'role', role, name: accName, exact: true });

    if (el.labels && el.labels.length) {
      const lbl = norm(Array.from(el.labels).map((l) => l.textContent).join(' '));
      if (lbl) push({ kind: 'label', value: lbl, exact: true });
    } else if (el.getAttribute('aria-label')) {
      push({ kind: 'label', value: norm(el.getAttribute('aria-label')), exact: true });
    }

    const ph = el.getAttribute('placeholder');
    if (ph) push({ kind: 'placeholder', value: ph, exact: true });

    const isPw = el.localName === 'input' && (el.getAttribute('type') || '').toLowerCase() === 'password';
    if (!isPw && !/^(input|textarea|select)$/.test(el.localName)) {
      const txt = norm(el.textContent || '');
      if (txt && txt.length <= 80) push({ kind: 'text', value: txt, exact: true });
    }
    // A nameless role matches every sibling of that role: only use it when nothing else identifies `el`.
    if (role && !accName && !out.length) push({ kind: 'role', role });

    const cssSel = buildCssPath(el);
    if (cssSel) push({ kind: 'css', value: cssSel });

    const xp = buildXpath(el);
    if (xp) push({ kind: 'xpath', value: xp });

    return out;
  }

  let hlHost = null;
  let hlTimer = null;
  function clearHighlights() {
    if (hlTimer) { clearTimeout(hlTimer); hlTimer = null; }
    if (hlHost && hlHost.isConnected) hlHost.remove();
    hlHost = null;
  }
  function drawHighlights(els) {
    clearHighlights();
    if (!els.length) return;
    hlHost = document.createElement('div');
    hlHost.setAttribute('data-noj-overlay', 'highlight');
    const sr = hlHost.attachShadow({ mode: 'open' });
    const wrap = document.createElement('div');
    wrap.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483646;';
    for (const el of els.slice(0, 20)) {
      const r = el.getBoundingClientRect();
      const box = document.createElement('div');
      box.style.cssText = `position:fixed;left:${r.x}px;top:${r.y}px;width:${r.width}px;height:${r.height}px;border:2px solid #2563eb;background:rgba(37,99,235,0.12);box-sizing:border-box;`;
      wrap.appendChild(box);
    }
    sr.appendChild(wrap);
    (document.body || document.documentElement).appendChild(hlHost);
    hlTimer = setTimeout(clearHighlights, 2000);
  }

  let pickerActive = false;
  let pickerHost = null;
  let pickerBox = null;
  let pickerTip = null;
  function onPickerMove(e) {
    if (!pickerActive || !pickerBox || !pickerTip) return;
    const el = e.composedPath ? e.composedPath()[0] : e.target;
    if (!el || el.nodeType !== 1 || el === pickerHost) return;
    const r = el.getBoundingClientRect();
    pickerBox.style.cssText = `position:fixed;left:${r.x}px;top:${r.y}px;width:${r.width}px;height:${r.height}px;border:2px solid #16a34a;background:rgba(22,163,74,0.12);pointer-events:none;box-sizing:border-box;`;
    const role = roleOf(el) || el.localName;
    const cands = buildCandidates(el);
    const best = cands.find((c) => c.matchCount === 1) || cands[0];
    pickerTip.textContent = `${el.localName} (${role}) · ${best ? best.matchCount + ' match' : '0'}`;
    pickerTip.style.cssText = `position:fixed;left:${Math.max(4, r.x)}px;top:${Math.max(4, r.y - 24)}px;background:#111827;color:#fff;font:12px/1.4 monospace;padding:2px 6px;border-radius:3px;pointer-events:none;`;
  }
  function onPickerClick(e) {
    if (!pickerActive) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    const el = e.composedPath ? e.composedPath()[0] : e.target;
    if (!el || el.nodeType !== 1) return;
    const isPassword = isPasswordField(el);
    const payload = {
      type: 'pick',
      tagName: el.localName,
      isPassword,
      candidates: buildCandidates(el),
    };
    stopPickerOverlay();
    if (typeof globalThis.__nojBridge === 'function') {
      globalThis.__nojBridge(JSON.stringify(payload));
    }
  }
  function onPickerKey(e) {
    if (pickerActive && e.key === 'Escape') {
      e.preventDefault();
      stopPickerOverlay();
      if (typeof globalThis.__nojBridge === 'function') {
        globalThis.__nojBridge(JSON.stringify({ type: 'pickCancelled' }));
      }
    }
  }
  function startPickerOverlay() {
    if (pickerActive) return;
    pickerActive = true;
    pickerHost = document.createElement('div');
    pickerHost.setAttribute('data-noj-overlay', 'picker');
    const sr = pickerHost.attachShadow({ mode: 'open' });
    const wrap = document.createElement('div');
    wrap.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483647;';
    pickerBox = document.createElement('div');
    pickerTip = document.createElement('div');
    wrap.appendChild(pickerBox);
    wrap.appendChild(pickerTip);
    sr.appendChild(wrap);
    (document.body || document.documentElement).appendChild(pickerHost);
    document.addEventListener('mousemove', onPickerMove, true);
    document.addEventListener('click', onPickerClick, true);
    document.addEventListener('keydown', onPickerKey, true);
  }
  function stopPickerOverlay() {
    pickerActive = false;
    document.removeEventListener('mousemove', onPickerMove, true);
    document.removeEventListener('click', onPickerClick, true);
    document.removeEventListener('keydown', onPickerKey, true);
    if (pickerHost && pickerHost.isConnected) pickerHost.remove();
    pickerHost = null;
    pickerBox = null;
    pickerTip = null;
  }

  let recActive = false;
  let assertMenuHost = null;
  function sendBridge(msg) {
    if (typeof globalThis.__nojBridge === 'function') {
      try { globalThis.__nojBridge(JSON.stringify(msg)); } catch {}
    }
  }
  // Fields seen as type=password stay secret after a "show password" toggle turns them into text.
  // ponytail: a framework that replaces the input node on toggle escapes this; needs autocomplete=*password*
  const pwFields = new WeakSet();
  function rememberPasswords() {
    for (const el of allElements()) if (el.localName === 'input' && el.type === 'password') pwFields.add(el);
  }
  function isPasswordField(el) {
    if (!el || el.nodeType !== 1) return false;
    if (el.localName === 'input' && el.type === 'password') pwFields.add(el);
    if (pwFields.has(el)) return true;
    const ac = (el.getAttribute('autocomplete') || '').toLowerCase();
    return ac.includes('password');
  }
  function suggestSecretName(el) {
    const raw = el.getAttribute('name') || el.id || el.getAttribute('aria-label') || 'password';
    return String(raw).toLowerCase().replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '') || 'password';
  }
  function recTarget(e) {
    const el = e.composedPath ? e.composedPath()[0] : e.target;
    if (!el || el.nodeType !== 1) return null;
    // composedPath crosses the overlay's shadow root, closest() does not.
    if (e.composedPath().some((n) => n.nodeType === 1 && n.hasAttribute('data-noj-overlay'))) return null;
    return el;
  }
  function closeAssertMenu() {
    if (assertMenuHost && assertMenuHost.isConnected) assertMenuHost.remove();
    assertMenuHost = null;
  }
  let enterPressed = false;
  function onRecClick(e) {
    if (!recActive || e.button !== 0) return;
    rememberPasswords();
    closeAssertMenu();
    const el = recTarget(e);
    // A click synthesized by Enter (implicit submit, focused button) replays with the recorded key.
    if (!el || (enterPressed && e.detail === 0)) return;
    if (el.localName === 'input' && /^(checkbox|radio)$/i.test(el.type)) {
      sendBridge({ kind: 'record', event: { type: 'check', candidates: buildCandidates(el), checked: !!el.checked } });
      return;
    }
    noteDateOwner(el);
    if (recDateClick(el) || recGridClick(el)) return;
    if (el.localName === 'input' && !/^(button|submit|reset|image)$/i.test(el.type)) return;
    if (el.localName === 'textarea' || el.localName === 'select') return;
    sendBridge({ kind: 'record', event: { type: 'click', candidates: buildCandidates(el) } });
  }
  function sendWidget(target, adapterId, meta) {
    sendBridge({ kind: 'record', event: { type: 'click', candidates: buildCandidates(target), widget: { adapterId, meta } } });
  }

  // Records a grid cell click as `clickCell`; false means "record a plain click".
  function recGridClick(el) {
    const cell = el.closest('.ag-cell[col-id]');
    const root = cell && cell.closest('.ag-root-wrapper');
    const row = cell && cell.closest('.ag-row[row-index]');
    if (!root || !row || el.closest('input, select, textarea, label, [contenteditable="true"]')) return false;
    // Replay clicks the cell's first control, else the cell itself: other targets stay plain clicks.
    const control = cell.querySelector('button, a, [role="button"]');
    if (control && !containsDeep(control, el)) return false;
    const rowIndex = row.getAttribute('row-index');
    const cells = Array.from(root.querySelectorAll('.ag-cell[col-id]'));
    // Pinned columns live in sibling row elements sharing the row-index.
    const sameRow = cells.filter((c) => c.closest('.ag-row')?.getAttribute('row-index') === rowIndex);
    const column = cell.getAttribute('col-id');
    const meta = { op: 'clickCell', column, targetColumn: column, exact: true };
    // ponytail: uniqueness is checked over rendered rows only; a virtualised duplicate needs an edited rowText
    const key = [cell, ...sameRow].find((c) => {
      const text = norm(c.textContent);
      const col = c.getAttribute('col-id');
      return text && cells.filter((o) => o.getAttribute('col-id') === col && norm(o.textContent) === text).length === 1;
    });
    if (key) {
      meta.column = key.getAttribute('col-id');
      meta.rowText = norm(key.textContent);
    } else {
      meta.rowIndex = rowIndex;
    }
    sendWidget(root, 'ag-grid', meta);
    return true;
  }

  const DATE_LIBS = [
    {
      adapterId: 'mat-datepicker',
      calendar: '.mat-calendar, .mat-datepicker-content',
      nav: '.mat-calendar-header, mat-year-view, mat-multi-year-view',
      day: '.mat-calendar-body-cell',
    },
    {
      adapterId: 'primeng-calendar',
      calendar: '.p-datepicker, .p-datepicker-panel',
      nav: '.p-datepicker-header, .p-monthpicker, .p-yearpicker, .p-datepicker-month-view, .p-datepicker-year-view',
      day: 'td',
    },
    {
      adapterId: 'multi-date-picker',
      calendar: '.rmdp-wrapper, .rmdp-calendar',
      nav: '.rmdp-header, .rmdp-month-picker, .rmdp-year-picker',
      day: '.rmdp-day',
    },
  ];
  const DATE_TOGGLE = '.mat-datepicker-toggle, .p-datepicker-trigger, .p-datepicker-dropdown';
  const DATE_FIELD = '.mat-datepicker-field, mat-form-field, p-calendar, p-datepicker, .p-calendar, .p-datepicker, .rmdp-container, .rmdp-wrapper';
  const DATE_INPUT = 'input.mat-datepicker-input, p-calendar input, p-datepicker input, .p-calendar input, .p-datepicker input, input.rmdp-input, .rmdp-container input, .rmdp-wrapper input';
  const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
  // The date field last used, for popups rendered outside their field (CDK overlay, appendTo body).
  let dateOwner = null;
  // Input of the last recorded pick: the library's own synthetic `input` for it is not a second step.
  let pickedInput = null;

  function dateInputOf(el) {
    if (el.matches(DATE_INPUT)) return el;
    for (let f = el.closest(DATE_FIELD); f; f = f.parentElement && f.parentElement.closest(DATE_FIELD)) {
      const input = f.querySelector(DATE_INPUT);
      if (input) return input;
    }
    return null;
  }
  function noteDateOwner(el) {
    const input = dateInputOf(el);
    if (input) dateOwner = input;
  }
  function onRecFocus(e) {
    const el = recActive && recTarget(e);
    if (el) noteDateOwner(el);
  }

  const isoDate = (y, m, d) => `${y}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`;
  // ponytail: English month names only; localised calendars without data attributes are not recognised
  function dateFromText(text, dayOfMonth) {
    const s = text.toLowerCase();
    const iso = /\d{4}-\d{2}-\d{2}/.exec(s);
    if (iso) return iso[0];
    const m = MONTHS.findIndex((n) => s.includes(n) || new RegExp(`\\b${n.slice(0, 3)}\\b`).test(s));
    const y = /\d{4}/.exec(s);
    const d = dayOfMonth || (/(?:^|\D)(\d{1,2})(?!\d)/.exec(s) || [])[1];
    return m >= 0 && y && d ? isoDate(y[0], m + 1, d) : null;
  }
  function dayDate(lib, day) {
    const iso = day.getAttribute('data-iso');
    if (iso) return iso;
    if (lib.adapterId === 'primeng-calendar') {
      // PrimeNG's data-date is `year-month-day` with a zero-based month.
      const marked = day.querySelector('[data-date]');
      const m = marked && /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(marked.getAttribute('data-date'));
      if (m) return isoDate(m[1], Number(m[2]) + 1, m[3]);
    }
    const labelled = dateFromText(day.getAttribute('aria-label') || '');
    if (labelled) return labelled;
    if (day.matches('.p-datepicker-other-month, .rmdp-deactive, .rmdp-day-hidden')) return null;
    const scope = day.closest('.p-datepicker-group, .p-datepicker, .p-datepicker-panel, .rmdp-calendar, .rmdp-wrapper');
    const head = scope && scope.querySelector('.p-datepicker-title, .rmdp-header-values');
    const n = /^\d{1,2}/.exec(norm(day.textContent));
    return head && n ? dateFromText(head.textContent, n[0]) : null;
  }
  // Collapses open/navigate/pick into one `setDate`; true means the click needs no other step.
  function recDateClick(el) {
    const toggle = el.closest(DATE_TOGGLE);
    if (toggle) return !!dateInputOf(toggle);
    const lib = DATE_LIBS.find((l) => el.closest(l.calendar));
    if (!lib) return false;
    // react-multi-date-picker with `render={<Icon />}` has no input: the container is the target.
    let input = dateInputOf(el) || el.closest('.rmdp-container') || (dateOwner && dateOwner.isConnected ? dateOwner : null);
    if (!input) {
      const all = document.querySelectorAll(DATE_INPUT);
      if (all.length === 1) input = all[0];
    }
    if (!input) return false;
    // Month-only and year-only pickers: that grid is the value, not navigation.
    const only = el.closest('.rmdp-month-picker.only, .rmdp-year-picker.only') && el.closest('.rmdp-day');
    if (only) {
      const text = norm(only.textContent).toLowerCase();
      const head = only.closest('.rmdp-wrapper, .rmdp-calendar').querySelector('.rmdp-header-values');
      const year = /\d{4}/.exec(head ? head.textContent : '');
      const month = MONTHS.indexOf(text) + 1;
      const date = /^\d{4}$/.test(text) ? `${text}-01-01` : month && year ? `${year[0]}-${String(month).padStart(2, '0')}-01` : null;
      if (!date) return false;
      pickedInput = input;
      sendWidget(input, lib.adapterId, { op: 'setDate', date });
      return true;
    }
    if (el.closest(lib.nav)) return true;
    const day = el.closest(lib.day);
    if (!day) return false;
    if (el.closest('.p-disabled, .rmdp-disabled, .mat-calendar-body-disabled, [aria-disabled="true"], :disabled')) return true;
    const date = dayDate(lib, day);
    if (!date) return false;
    pickedInput = input;
    sendWidget(input, lib.adapterId, { op: 'setDate', date });
    return true;
  }
  function onRecDblClick(e) {
    if (!recActive) return;
    const el = recTarget(e);
    if (!el) return;
    sendBridge({ kind: 'record', event: { type: 'doubleClick', candidates: buildCandidates(el) } });
  }
  function onRecInput(e) {
    if (!recActive) return;
    const el = recTarget(e);
    if (!el) return;
    // Toggles are recorded by onRecClick, files by onRecChange.
    if (el.localName === 'input' && /^(checkbox|radio|button|submit|reset|image|file)$/i.test(el.type)) return;
    if (!e.isTrusted && el === pickedInput) return;
    if (isPasswordField(el)) {
      // SEC-37: never read el.value or event.data on password fields.
      sendBridge({ kind: 'record', event: { type: 'passwordInput', candidates: buildCandidates(el), suggestedName: suggestSecretName(el) } });
      return;
    }
    if (el.localName === 'input' || el.localName === 'textarea') {
      sendBridge({ kind: 'record', event: { type: 'input', candidates: buildCandidates(el), value: String(el.value || '') } });
    }
  }
  function onRecChange(e) {
    if (!recActive) return;
    const el = recTarget(e);
    if (!el) return;
    if (el.localName === 'select') {
      sendBridge({ kind: 'record', event: { type: 'select', candidates: buildCandidates(el), value: String(el.value || '') } });
    } else if (el.localName === 'input' && (el.type || '').toLowerCase() === 'file') {
      const files = Array.from(el.files || []).map((f) => f.name);
      sendBridge({ kind: 'record', event: { type: 'uploadFile', candidates: buildCandidates(el), files } });
    }
  }
  function onRecKeyDown(e) {
    if (!recActive) return;
    if (e.key === 'Enter' || e.key === ' ') rememberPasswords();
    if (!/^(Enter|Tab|Escape)$/.test(e.key)) return;
    if (e.key === 'Enter') {
      enterPressed = true;
      setTimeout(() => { enterPressed = false; });
    }
    sendBridge({
      kind: 'record',
      event: { type: 'key', key: e.key, control: !!e.ctrlKey, shift: !!e.shiftKey, alt: !!e.altKey, meta: !!e.metaKey },
    });
  }
  function onRecContextMenu(e) {
    if (!recActive) return;
    const el = recTarget(e);
    if (!el) return;
    e.preventDefault();
    closeAssertMenu();
    const cands = buildCandidates(el);
    const isPw = isPasswordField(el);
    const txt = isPw ? '' : norm(el.innerText != null ? el.innerText : el.textContent || '');
    const val = isPw ? '' : ('value' in el && typeof el.value === 'string' ? el.value : '');
    assertMenuHost = document.createElement('div');
    assertMenuHost.setAttribute('data-noj-overlay', 'assert-menu');
    const sr = assertMenuHost.attachShadow({ mode: 'open' });
    const menu = document.createElement('div');
    menu.style.cssText = `position:fixed;left:${e.clientX}px;top:${e.clientY}px;z-index:2147483647;background:#111827;color:#fff;border-radius:6px;padding:4px;display:flex;flex-direction:column;gap:2px;font:12px sans-serif;box-shadow:0 4px 16px rgba(0,0,0,0.35);`;
    const items = [
      ['Assert visible', { check: 'visible', candidates: cands }],
      ['Assert text equals', { check: 'textEquals', candidates: cands, expected: txt }],
      ['Assert value equals', { check: 'valueEquals', candidates: cands, expected: val }],
      ['Assert enabled', { check: 'enabled', candidates: cands }],
      // The engine's only substring URL check is the regex one, so the path is escaped.
      ['Assert URL contains', { check: 'urlMatches', candidates: [], expected: location.pathname.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') }],
    ];
    for (const [label, spec] of items) {
      const b = document.createElement('button');
      b.textContent = label;
      b.style.cssText = 'background:transparent;color:#fff;border:none;text-align:left;padding:4px 8px;cursor:pointer;';
      b.onclick = () => {
        sendBridge({ kind: 'record', event: { type: 'insertAssertion', ...spec } });
        closeAssertMenu();
      };
      menu.appendChild(b);
    }
    sr.appendChild(menu);
    (document.body || document.documentElement).appendChild(assertMenuHost);
  }
  function startRec() {
    if (recActive) return;
    recActive = true;
    rememberPasswords();
    document.addEventListener('pointerdown', rememberPasswords, true);
    document.addEventListener('click', onRecClick, true);
    document.addEventListener('focusin', onRecFocus, true);
    document.addEventListener('dblclick', onRecDblClick, true);
    document.addEventListener('input', onRecInput, true);
    document.addEventListener('change', onRecChange, true);
    document.addEventListener('keydown', onRecKeyDown, true);
    document.addEventListener('contextmenu', onRecContextMenu, true);
  }
  function stopRec() {
    recActive = false;
    closeAssertMenu();
    document.removeEventListener('pointerdown', rememberPasswords, true);
    document.removeEventListener('click', onRecClick, true);
    document.removeEventListener('focusin', onRecFocus, true);
    document.removeEventListener('dblclick', onRecDblClick, true);
    document.removeEventListener('input', onRecInput, true);
    document.removeEventListener('change', onRecChange, true);
    document.removeEventListener('keydown', onRecKeyDown, true);
    document.removeEventListener('contextmenu', onRecContextMenu, true);
  }

  function detectWidgetFor(el) {
    if (el.closest('.ag-root-wrapper')) return { adapterId: 'ag-grid', meta: {} };
    if (el.closest('.mat-datepicker-field, .mat-calendar, .mat-datepicker-content')) return { adapterId: 'mat-datepicker', meta: {} };
    if (el.closest('.p-calendar, .p-datepicker')) return { adapterId: 'primeng-calendar', meta: {} };
    if (el.closest('.rmdp-wrapper')) return { adapterId: 'multi-date-picker', meta: {} };
    if (el.closest('.cdk-overlay-container, .MuiModal-root, .MuiPopover-root, [data-base-ui-portal], [role="dialog"], [role="listbox"], [role="menu"]')) {
      return { adapterId: 'overlay', meta: {} };
    }
    return null;
  }

  async function runAgGridOp(el, op, args) {
    const root = el.closest('.ag-root-wrapper') || (el.classList.contains('ag-root-wrapper') ? el : null);
    if (!root) return { error: 'not an ag-grid' };
    if (op === 'waitRows') {
      // The driver's step deadline normally ends the wait; the cap only stops an abandoned loop.
      for (const end = performance.now() + 60000; performance.now() < end; await nextFrame()) {
        if (!root.isConnected) return DETACHED;
        const loading = root.querySelector('.ag-overlay-loading-center');
        const count = root.querySelectorAll('.ag-row').length;
        if (count > 0 && (!loading || !isVisible(loading))) return { ready: true, count };
      }
      return { error: 'ag-grid rows not ready' };
    }
    const vp = root.querySelector('.ag-body-viewport');
    const cellOf = (col) => `.ag-cell[col-id="${cssEscapeIdent(String(col))}"]`;
    const exact = args.exact === true;
    // Virtualised columns: scroll the center viewport sideways until the column renders.
    const hv = root.querySelector('.ag-center-cols-viewport') || vp;
    const revealColumn = async (col) => {
      if (!col || !hv || root.querySelector(cellOf(col))) return;
      const scrollTo = async (left) => {
        hv.scrollLeft = left;
        hv.dispatchEvent(new Event('scroll'));
        await nextFrame();
      };
      await scrollTo(0);
      let prev = -1;
      for (let i = 0; i < 100 && !root.querySelector(cellOf(col)) && hv.scrollLeft !== prev; i++) {
        prev = hv.scrollLeft;
        await scrollTo(prev + Math.max(50, Math.floor(hv.clientWidth * 0.8)));
      }
    };
    await revealColumn(args.column);
    const findMatchingRow = () => {
      for (const row of root.querySelectorAll('.ag-row')) {
        if (args.rowIndex != null && String(row.getAttribute('row-index')) === String(args.rowIndex)) return row;
        if (args.column && args.rowText != null) {
          const cell = row.querySelector(cellOf(args.column));
          if (cell && matches(cell.textContent, String(args.rowText), exact)) return row;
        } else if (args.rowText != null && matches(row.textContent, String(args.rowText), exact)) {
          return row;
        }
      }
      return null;
    };
    let row = findMatchingRow();
    if (!row && vp) {
      vp.scrollTop = 0;
      vp.dispatchEvent(new Event('scroll'));
      await nextFrame();
      let prev = -1;
      for (let i = 0; i < 60 && !row; i++) {
        row = findMatchingRow();
        if (row) break;
        if (vp.scrollTop === prev) break;
        prev = vp.scrollTop;
        vp.scrollTop += Math.max(100, Math.floor((vp.clientHeight || 200) * 0.8));
        vp.dispatchEvent(new Event('scroll'));
        await nextFrame();
      }
      // The last scroll may have rendered the row.
      row = row || findMatchingRow();
    }
    if (!row) return { error: 'row not found' };
    if (op === 'findRow') {
      return { found: true, rowIndex: row.getAttribute('row-index') };
    }
    const targetCol = args.targetColumn || args.column;
    const rowIndex = row.getAttribute('row-index');
    await revealColumn(targetCol);
    // Looked up by row-index: pinned and re-rendered columns live in other row elements.
    const cell = root.querySelector(`.ag-row[row-index="${cssEscapeIdent(String(rowIndex))}"] ${targetCol ? cellOf(targetCol) : '.ag-cell'}`);
    if (!cell) return { error: 'cell not found' };
    if (op === 'readCell') {
      // Boolean columns render a bare checkbox with no text.
      const box = cell.querySelector('input[type="checkbox"]');
      return { value: norm(cell.textContent || '') || (box ? String(box.checked) : '') };
    }
    if (op === 'clickCell') {
      const btn = cell.querySelector('button, a, [role="button"]') || cell;
      btn.click();
      return { ok: true, value: norm(cell.textContent || '') };
    }
    return { error: 'unknown ag-grid op: ' + op };
  }

  // react-multi-date-picker: drive the real calendar. Writing the input bypasses React state.
  async function rmdpSetDate(root, iso) {
    const [ty, tm, td] = iso.split('-').map(Number);
    const open = () => root.querySelector('.rmdp-wrapper') || document.querySelector('.rmdp-wrapper');
    if (!open()) {
      let trigger = root.querySelector('input');
      if (trigger) trigger.focus();
      // A custom `render` puts onClick on any depth (often an <svg>): click the innermost node and let it bubble.
      for (let n = root; !trigger; n = n.firstElementChild) if (!n.firstElementChild) trigger = n;
      trigger.dispatchEvent(new MouseEvent('click', { bubbles: true }));
      for (let i = 0; i < 40 && !open(); i++) await nextFrame();
    }
    const cal = open();
    if (!cal) return { error: 'date picker did not open' };
    let seen = '';
    for (let i = 0; i < 600; i++) {
      const view = cal.querySelector('.rmdp-day-picker[data-active="true"], .rmdp-month-picker[data-active="true"], .rmdp-year-picker[data-active="true"]');
      const head = norm((cal.querySelector('.rmdp-header-values') || {}).textContent).toLowerCase();
      const year = Number((/\d{4}/.exec(head) || [])[0]);
      const month = MONTHS.findIndex((n) => head.includes(n)) + 1;
      if (!view) return { error: 'unsupported date picker view' };
      const cells = Array.from(view.querySelectorAll('.rmdp-day:not(.rmdp-day-hidden):not(.rmdp-deactive)'));
      const labelled = (text) => cells.find((c) => norm(c.textContent).toLowerCase() === text);
      let cell = null;
      let forward;
      if (view.classList.contains('rmdp-year-picker')) {
        cell = labelled(String(ty));
        forward = ty > Number(norm((cells[0] || {}).textContent));
      } else if (view.classList.contains('rmdp-month-picker')) {
        if (year === ty) cell = labelled(MONTHS[tm - 1]);
        forward = ty > year;
      } else {
        if (!month) return { error: 'unsupported date picker header (English month names only): ' + head };
        if (year === ty && month === tm) cell = labelled(String(td));
        forward = ty * 12 + tm > year * 12 + month;
      }
      if (cell) {
        if (cell.classList.contains('rmdp-disabled')) return { error: 'date is disabled: ' + iso };
        cell.click();
        await nextFrame();
        if (open()) document.body.click();
        return { ok: true, value: iso };
      }
      const arrow = cal.querySelector(forward ? '.rmdp-arrow-container.rmdp-right' : '.rmdp-arrow-container.rmdp-left');
      const state = head + '|' + cells.map((c) => c.textContent).join(',');
      if (!arrow || state === seen) return { error: 'date out of range: ' + iso };
      seen = state;
      arrow.click();
      await nextFrame();
    }
    return { error: 'date not reachable: ' + iso };
  }

  function runDatePickerOp(el, adapterId, op, args) {
    if (op !== 'setDate') return { error: 'unknown datepicker op: ' + op };
    const iso = String(args.date || '');
    if (!/^\d{4}-\d{2}-\d{2}$/.test(iso)) return { error: 'invalid ISO date: ' + iso };
    const rmdp = adapterId === 'multi-date-picker' && (el.closest('.rmdp-container') || el.querySelector('.rmdp-container'));
    if (rmdp) return rmdpSetDate(rmdp, iso);
    const input = el.localName === 'input' ? el : el.querySelector('input');
    if (adapterId === 'mat-datepicker') {
      const root = el.closest('.mat-datepicker-field') || el.parentElement || document;
      const toggle = root.querySelector('.mat-datepicker-toggle');
      const popup = document.querySelector('.mat-datepicker-content');
      if (popup && popup.hidden && toggle) toggle.click();
      const [ty, tm] = iso.split('-').map(Number);
      for (let i = 0; i < 48; i++) {
        const cell = document.querySelector(`.mat-calendar-body-cell[data-iso="${iso}"]`);
        if (cell) {
          cell.click();
          return { ok: true, value: input ? input.value : iso };
        }
        const cal = document.querySelector('.mat-calendar');
        const cy = Number(cal && cal.dataset.year || ty);
        const cm = Number(cal && cal.dataset.month || tm);
        const diff = (ty - cy) * 12 + (tm - cm);
        if (diff === 0) break;
        const nav = document.querySelector(diff > 0 ? '.mat-calendar-next-button' : '.mat-calendar-previous-button');
        if (!nav) break;
        nav.click();
      }
    }
    if (input) {
      nativeSet(input, iso);
      fire(input, 'input');
      fire(input, 'change');
      return { ok: true, value: input.value };
    }
    return { error: 'date input not found' };
  }

  async function runOverlayOp(el, op, args) {
    const portalSelector = '.cdk-overlay-container, .MuiModal-root, .MuiPopover-root, [data-base-ui-portal], [role="dialog"], [role="listbox"], [role="menu"], [role="status"]';
    if (op === 'selectPortalOption') {
      const findOpt = () => {
        for (const p of document.querySelectorAll(portalSelector)) {
          for (const opt of p.querySelectorAll('[role="option"], [role="menuitem"], li, button')) {
            if (isVisible(opt) && matches(opt.textContent, String(args.text || ''), false)) return opt;
          }
        }
        return null;
      };
      let opt = findOpt();
      if (!opt) el.click();
      // Click only once the option is there, holds still and its panel has finished animating.
      let last = null;
      for (const end = performance.now() + 5000; performance.now() < end; await nextFrame()) {
        opt = findOpt();
        const now = opt && box(opt);
        if (opt && now === last && checkAnimations(opt).settled) break;
        last = now;
      }
      if (!opt) return { error: 'overlay option not found: ' + args.text };
      opt.click();
      return { ok: true, value: norm(opt.textContent || '') };
    }
    if (op === 'targetOverlay') {
      for (const p of document.querySelectorAll(portalSelector)) {
        if (!isVisible(p)) continue;
        if (args.text) {
          for (const node of p.querySelectorAll('button, a, [role="button"], [role="option"], [role="menuitem"]')) {
            if (isVisible(node) && matches(node.textContent, String(args.text), false)) {
              node.click();
              return { ok: true, value: norm(node.textContent || '') };
            }
          }
        }
        return { ok: true, value: norm(p.textContent || '') };
      }
      return { error: 'no visible overlay found' };
    }
    return { error: 'unknown overlay op: ' + op };
  }

  function runWidgetOp(el, adapterId, op, args) {
    if (adapterId === 'ag-grid') return runAgGridOp(el, op, args);
    if (adapterId === 'mat-datepicker' || adapterId === 'primeng-calendar' || adapterId === 'multi-date-picker') {
      return runDatePickerOp(el, adapterId, op, args);
    }
    if (adapterId === 'overlay') return runOverlayOp(el, op, args);
    return { error: 'unknown widget adapter: ' + adapterId };
  }

  function checkAnimations(el) {
    if (typeof el.getAnimations !== 'function') return { settled: true, animations: [] };
    const targets = [el];
    const panels = '.cdk-overlay-container, .MuiModal-root, [data-base-ui-portal], [role="dialog"], [role="menu"], [role="listbox"]';
    for (let p = el.parentElement; p && (p = p.closest(panels)); p = p.parentElement) targets.push(p);
    const active = [];
    for (const t of targets) {
      for (const anim of t.getAnimations({ subtree: false })) {
        if (anim.playState !== 'running') continue;
        const timing = anim.effect && anim.effect.getComputedTiming ? anim.effect.getComputedTiming() : null;
        if (timing && timing.iterations === Infinity) continue;
        active.push(anim.animationName || anim.transitionProperty || 'animation');
      }
    }
    return { settled: active.length === 0, animations: active };
  }
})();
