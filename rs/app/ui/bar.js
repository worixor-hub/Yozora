'use strict';
const address = $('#address');
for (const [id, name] of [['back','back'],['forward','forward'],['home','home'],['mini','mini'],['menu','menu']]) $('#' + id).append(icon(name));
let state = null, typed = false, dragged = null, toastTimer = 0, hintKey = '', seenTabs = new Set();
function closeTab(el, id) { if (el && !el.classList.contains('closing')) { el.classList.add('closing'); setTimeout(() => send('close', id), 150); } else send('close', id); }
function render() {
  const s = state;
  lang = s.lang; translate();
  document.documentElement.style.setProperty('--accent', s.accent);
  document.body.classList.toggle('private', s.isPrivate);
  const tabs = s.tabs.map(t => {
    const name = t.title || tr(t.isPrivate ? 'Private tab' : 'New tab');
    let mark;
    if (t.loading) mark = el('span', { className: 'spin' });
    else if (t.muted) mark = icon('muted');
    else if (t.audio) mark = icon('sound');
    else if (typeof t.icon === 'string' && t.icon.startsWith('data:image/png;base64,')) mark = el('img', { src: t.icon, alt: '' });
    else if (t.isPrivate) mark = icon('moon');
    else if (t.pinned) mark = icon('pin');
    else mark = el('span', { className: 'dot' });
    const x = el('button', { className: 'x', title: tr('Close') }, icon('close'));
    x.onclick = e => { e.stopPropagation(); closeTab(n, t.id); };
    const isNew = !seenTabs.has(t.id);
    if (isNew) seenTabs.add(t.id);
    const n = el('div', { className: 'tab' + (t.id === s.active ? ' on' : '') + (t.pinned ? ' pinned' : '') + (isNew ? ' enter' : ''), title: name, draggable: true }, 
      mark, el('span', { className: 'name', textContent: name }), x);
    n.onclick = () => send('select', t.id);
    n.onauxclick = e => { if (e.button === 1) closeTab(n, t.id); };
    n.oncontextmenu = e => { e.preventDefault(); send('tabmenu', t.id); };
    n.ondragstart = e => { dragged = t.id; e.dataTransfer.setData('text/plain', ''); };
    n.ondragover = e => e.preventDefault();
    n.ondrop = e => { e.preventDefault(); if (dragged !== null && dragged !== t.id) send('move', dragged, t.id); dragged = null; };
    return n;
  });
  const add = el('button', { id: 'add', title: tr('New tab') + ' (Ctrl+T)' }, icon('plus'));
  add.onclick = () => send('newtab');
  $('#progress').classList.toggle('on', !!s.loading);
  $('#tabs').replaceChildren(...tabs, add);
  if (!typed || document.activeElement !== address) { address.value = s.url; typed = false; }
  const key = JSON.stringify(s.suggestions.map(l => l.url));
  if (key !== hintKey) { hintKey = key; showSuggest(); }
  $('#back').disabled = !s.canBack;
  $('#forward').disabled = !s.canForward;
  $('#reload').disabled = !s.web;
  $('#reload').replaceChildren(icon(s.loading ? 'stop' : 'reload'));
  $('#star').replaceChildren(icon('star'));
  $('#star').classList.toggle('on', s.web && s.bookmarked);
  $('#star').disabled = !s.web;
  $('#mini').disabled = !s.web;
  const shield = $('#shield');
  shield.className = s.shielded ? 'on' : 'off';
  shield.disabled = !s.web;
  shield.title = tr(s.shielded ? 'Shield on: click to allow ads on this site' : 'Shield off: click to block ads here');
  shield.replaceChildren(icon('shield'), ...(s.web && s.shielded && s.blocked ? [el('b', { textContent: s.blocked > 999 ? '999+' : s.blocked })] : []));
  const mark = s.isPrivate ? 'moon' : !s.web ? 'spark' : s.secure ? 'lock' : 'warn';
  $('#badge').replaceChildren(icon(mark), ...(s.isPrivate ? [tr('Private')] : []));
}
function showSuggest() {
  const q = address.value.trim().toLowerCase();
  const box = $('#suggest');
  if (!state || !q) { box.hidden = true; send('suggestClose'); return; }
  const seen = new Set(), items = [];
  for (const l of state.suggestions) {
    if ((l.url.toLowerCase().includes(q) || (l.title || '').toLowerCase().includes(q)) && !seen.has(l.url)) { seen.add(l.url); items.push([l.url, l.title || l.url]); }
    if (items.length >= 6) break;
  }
  for (const suffix of ['home', 'official', 'wiki', 'studio']) {
    const v = address.value.trim() + ' ' + suffix;
    if (!seen.has(v)) { seen.add(v); items.push([v, v]); }
  }
  if (!items.length) { box.hidden = true; send('suggestClose'); return; }
  box.replaceChildren(...items.map(([value, label]) => {
    const row = el('button', { className: 'sg' }, el('span', { textContent: label }));
    row.onclick = () => { address.value = value; address.focus(); hideSuggest(); };
    return row;
  }));
  box.hidden = false;
  send('suggestOpen');
}
function hideSuggest() { $('#suggest').hidden = true; send('suggestClose'); }
address.oninput = () => { typed = true; showSuggest(); };
address.addEventListener('focus', showSuggest);
address.addEventListener('blur', () => setTimeout(hideSuggest, 150));
address.onfocus = () => address.select();
$('#form').onsubmit = e => { e.preventDefault(); typed = false; hideSuggest(); address.blur(); send('go', address.value); };
for (const id of ['back', 'forward', 'reload', 'home', 'star', 'mini', 'menu', 'shield']) $('#' + id).onclick = () => send(id);
document.addEventListener('keydown', e => { if (e.key === 'Escape') { typed = false; if (state) address.value = state.url; address.blur(); } });
bridge && bridge.addEventListener('message', e => {
  const m = e.data;
  if (m.t === 'state') { state = m; render(); }
  if (m.t === 'focus') { typed = false; address.focus(); address.select(); }
  if (m.t === 'toast') {
    $('#toast').textContent = m.text; $('#toast').hidden = false;
    clearTimeout(toastTimer); toastTimer = setTimeout(() => $('#toast').hidden = true, 3500);
  }
});
send('ready');
