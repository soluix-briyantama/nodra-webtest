// Tabs keyboard model for every [role=tablist]: click, arrows (wrap), Home/End, automatic activation.
document.querySelectorAll('[role=tablist]').forEach(list => {
  const tabs = [...list.querySelectorAll('[role=tab]')];
  const select = tab => {
    tabs.forEach(t => {
      const on = t === tab;
      t.setAttribute('aria-selected', on);
      t.tabIndex = on ? 0 : -1;
      document.getElementById(t.getAttribute('aria-controls')).hidden = !on;
    });
    tab.focus();
  };
  list.addEventListener('click', e => {
    const tab = e.target.closest('[role=tab]');
    if (tab && tabs.includes(tab)) select(tab);
  });
  list.addEventListener('keydown', e => {
    const i = tabs.indexOf(e.target);
    const to = { ArrowRight: (i + 1) % tabs.length, ArrowLeft: (i - 1 + tabs.length) % tabs.length, Home: 0, End: tabs.length - 1 }[e.key];
    if (i < 0 || to === undefined) return;
    e.preventDefault();
    select(tabs[to]);
  });
});
