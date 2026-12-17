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
    const own = norm(el.localName === 'input' ? el.value : el.textContent);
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
        for (const r of roots()) out.push(...r.querySelectorAll(String(loc.value)));
        return out;
      }
      case 'xpath': {
        // light DOM only
        const snap = document.evaluate(String(loc.value), document, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
        const out = [];
        for (let i = 0; i < snap.snapshotLength; i++) {
          const n = snap.snapshotItem(i);
          if (n.nodeType === 1) out.push(n);
        }
        return out;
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
      // rAF is throttled in background tabs; the timeout still bounds the loop via setTimeout
      await Promise.race([frame(), new Promise((r) => setTimeout(r, 50))]);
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

  globalThis.__tl = {
    config,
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
  };
})();
