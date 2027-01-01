'use strict';
const WALLS = [['starfall', 'Starfall hill'], ['sakura', 'Sakura evening'], ['rain', 'Rainy window'], ['sea', 'Summer sea'], ['meadow', 'Mountain meadow'], ['festival', 'Summer festival']];
// Night task 8: accent presets; the last swatch is the custom color picker.
const ACCENTS = [['#9db4ff', 'Periwinkle'], ['#7dd3fc', 'Sky'], ['#5eead4', 'Teal'], ['#34d399', 'Mint'],
  ['#fbbf24', 'Amber'], ['#fb7185', 'Rose'], ['#c084fc', 'Orchid'], ['#e2e8f0', 'Ice']];
let data = null, lastView = '', filter = '';
const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
const wall = new Wallpaper($('#sky'));
$('#go').append(icon('arrow'));
$('#leave').append(icon('close'));
const thumbs = {};
let importFrom = '', importBookmarks = true, importHistory = true, importEngine = true, importHome = true, importPasswords = true, extFolder = '';
function thumb(id) {
  if (!thumbs[id]) {
    const c = document.createElement('canvas');
    new Wallpaper(c, [320, 180]).show(id, false);
    thumbs[id] = c.toDataURL('image/png');
  }
  return thumbs[id];
}

function background() {
  const s = data.settings, moving = s.motion && !reduced, onHome = data.view === 'home';
  const media = s.wallpaper === 'custom' && s.customFile ? 'https://media.yozora.invalid/' + encodeURIComponent(s.customFile) : '';
  const video = /\.(mp4|webm)$/i.test(media);
  const photo = $('#photo'), film = $('#film');
  $('#sky').hidden = !!media;
  photo.hidden = !media || video;
  film.hidden = !media || !video;
  if (media && !video && photo.getAttribute('src') !== media) photo.src = media;
  if (media && video) {
    if (film.getAttribute('src') !== media) film.src = media;
    if (moving && onHome) film.play().catch(() => {}); else film.pause();
  } else { film.pause(); film.removeAttribute('src'); }
  if (media) wall.stop();
  else wall.show(WALLS.some(w => w[0] === s.wallpaper) ? s.wallpaper : 'starfall', moving && onHome);
  $('#pause').replaceChildren(icon(s.motion ? 'pause' : 'play'));
  $('#pause').title = tr(s.motion ? 'Pause animation' : 'Play animation');
}

function tick() {
  const now = new Date(), locale = lang === 'de' ? 'de-DE' : 'en-GB';
  $('#clock').textContent = now.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
  $('#date').textContent = now.toLocaleDateString(locale, { weekday: 'long', day: 'numeric', month: 'long' });
  const h = now.getHours(), hello = tr(h >= 5 && h < 11 ? 'Good morning' : h >= 11 && h < 18 ? 'Good afternoon' : 'Good evening');
  $('#greet').textContent = data.settings.name ? hello + ', ' + data.settings.name : hello;
}

const button = (text, click, cls) => { const b = el('button', { textContent: tr(text), type: 'button', className: cls || '' }); b.onclick = click; return b; };

function linkRow(l, ...extra) {
  const b = el('button', { className: 'link', type: 'button', title: l.url }, el('span', { textContent: l.title || l.url }), el('small', { textContent: l.url }));
  b.onclick = () => send('open', l.url);
  b.onauxclick = e => { if (e.button === 1) send('open', l.url, 'new'); };
  return el('div', { className: 'row' }, b, ...extra);
}

function filtered(items, draw) {
  const list = el('div', { id: 'list' });
  const box = el('input', { type: 'text', placeholder: tr('Filter…'), value: filter });
  const fill = () => {
    const q = filter.toLowerCase();
    const found = items.filter(l => (l.title + ' ' + l.url).toLowerCase().includes(q));
    const rows = found.slice(0, 300).map(draw);
    if (found.length > 300) rows.push(el('small', { textContent: tr('Showing the first 300. Use the filter to find more.') }));
    list.replaceChildren(...(rows.length ? rows : [el('p', { textContent: tr('Nothing here yet.') })]));
  };
  box.oninput = () => { filter = box.value; fill(); };
  fill();
  return [box, list];
}

function setting(key, label, control) {
  return el('label', { className: 'row' }, el('span', { textContent: tr(label) }), control);
}
function check(key, label, value, command) {
  const c = el('input', { type: 'checkbox', checked: value });
  c.onchange = () => command ? send(command, c.checked) : send('set', key, c.checked);
  return setting(key, label, c);
}
function choice(key, label, value, options) {
  const s = el('select', {}, ...options.map(([v, t]) => el('option', { value: v, textContent: t })));
  s.value = value;
  s.onchange = () => send('set', key, s.value);
  return setting(key, label, s);
}

const PANELS = {
  bookmarks: ['Bookmarks', () => filtered(data.bookmarks, l => linkRow(l, button('Delete', () => send('delBookmark', l.url))))],
  history: ['History', () => [button('Delete all history', () => send('clearHistory')),
    ...filtered(data.history, l => linkRow(l, button('Delete', () => send('delHistory', l.url))))]],
  reading: ['Reading list', () => filtered(data.reading, l => {
    const row = linkRow(l, button(l.read ? 'Mark unread' : 'Mark read', () => send('toggleRead', l.url)), button('Delete', () => send('delReading', l.url)));
    if (l.read) row.classList.add('read');
    return row;
  })],
  notes: ['Notes', () => {
    const t = el('textarea', { value: data.notes, maxLength: 100000, placeholder: tr('Write something…') });
    t.oninput = () => { data.notes = t.value; send('notes', t.value); };
    return [t, el('small', { textContent: tr('Saved on this PC only.') })];
  }],
  groups: ['Tab groups', () => {
    const name = el('input', { type: 'text', className: 'grow', placeholder: tr('Group name'), maxLength: 60 });
    const form = el('form', { className: 'row' }, name, el('button', { textContent: tr('Save open tabs') }));
    form.onsubmit = e => { e.preventDefault(); send('saveGroup', name.value); };
    return [form, ...data.groups.map(g => el('div', { className: 'row' },
      el('span', { className: 'grow', textContent: g.name + ' (' + g.pages.length + ')' }),
      button('Open', () => send('openGroup', g.name)), button('Delete', () => send('delGroup', g.name))))];
  }],
  commands: ['Commands and tabs', () => {
    const actions = [['New tab', 'newtab'], ['New private tab', 'private'], ['Reopen closed tab', 'reopen'], ['Mini player', 'mini'],
      ['Save page for later', 'readLater'], ['Bookmarks', 'bookmarks'], ['History', 'history'], ['Reading list', 'reading'],
      ['Tab groups', 'groups'], ['Notes', 'notes'], ['Settings', 'settings'], ['Import from another browser', 'import'], ['Extensions', 'extensions']];
    const items = [...data.tabs.map(t => ({ label: '▢ ' + (t.title || tr('New tab')), run: () => send('select', t.id) })),
      ...actions.map(([l, a]) => ({ label: '✦ ' + tr(l), run: () => a === 'import' || a === 'extensions' ? send('panel', a) : send('action', a) }))];
    const list = el('div'), box = el('input', { type: 'text', placeholder: tr('Search…') });
    let shown = [];
    const fill = () => {
      shown = items.filter(i => i.label.toLowerCase().includes(box.value.toLowerCase()));
      list.replaceChildren(...shown.map(i => { const b = el('button', { className: 'link', textContent: i.label }); b.onclick = i.run; return el('div', { className: 'row' }, b); }));
    };
    box.oninput = fill;
    box.onkeydown = e => { if (e.key === 'Enter' && shown[0]) shown[0].run(); };
    fill();
    setTimeout(() => box.focus());
    return [box, list];
  }],
  import: ['Import from another browser', () => {
    const note = el('p', { className: 'note', textContent: tr('Bookmarks, history, the search engine and the homepage are copied. Passwords (Chromium browsers) are shown only — never saved.') });
    if (!data.sources.length) return [note, el('p', { textContent: tr('No other browser was found on this PC.') })];
    if (!data.sources.includes(importFrom)) importFrom = data.sources[0];
    const list = el('div', { className: 'sources' }, ...data.sources.map(n => {
      const b = el('button', { type: 'button', className: n === importFrom ? 'on' : '', textContent: n });
      b.onclick = () => { importFrom = n; render(); };
      return b;
    }));
    const box = (label, value, change) => {
      const c = el('input', { type: 'checkbox', checked: value });
      c.onchange = () => change(c.checked);
      return setting('', label, c);
    };
    const pickPw = button(tr('Import passwords from a file…'), () => send('importPasswordsFile'), 'primary');
    const go = button(data.importing ? 'Importing…' : 'Import', () => {
      const what = [importBookmarks && 'bookmarks', importHistory && 'history', importEngine && 'searchengine', importHome && 'homepage', importPasswords && 'passwords'].filter(Boolean).join(',');
      if (what) send('import', importFrom, what);
    }, 'primary');
    go.disabled = data.importing;
    const pwRows = (data.passwords || []).map(p => {
      let shown = false;
      const val = el('span', { textContent: '••••••' });
      const reveal = button(tr('Show'), () => { shown = !shown; val.textContent = shown ? p.password : '••••••'; reveal.textContent = shown ? tr('Hide') : tr('Show'); });
      return el('div', { className: 'row' }, el('span', { textContent: `${p.url} (${p.user})` }), val, reveal);
    });
    return [note, list, box('Bookmarks', importBookmarks, v => importBookmarks = v), box('History', importHistory, v => importHistory = v),
      box('Search engine', importEngine, v => importEngine = v), box('Homepage', importHome, v => importHome = v),
      box('Passwords (shown only)', importPasswords, v => importPasswords = v),
      el('small', { textContent: tr('Close the other browser first for the best result.') }), pickPw, go,
      ...(data.importResult ? [el('p', { className: 'result', textContent: data.importResult })] : []),
      ...pwRows];
  }],
  extensions: ['Browser extensions', () => {
    const note = el('p', { className: 'note', textContent: tr('Unpacked extensions (like Bitwarden) run in normal tabs on the sites profile. Point this at the folder that contains manifest.json.') });
    const folder = el('input', { type: 'text', className: 'grow', value: extFolder, maxLength: 1000, placeholder: tr('Extension folder…') });
    folder.onchange = () => extFolder = folder.value.trim();
    const install = button('Install', () => { if (folder.value.trim()) send('ext', 'install', folder.value.trim()); }, 'primary');
    const rows = (data.extensions || []).map(e => {
      const c = el('input', { type: 'checkbox', checked: e.enabled });
      c.onchange = () => send('ext', 'toggle', e.id);
      return el('div', { className: 'row' },
        el('span', { className: 'grow', textContent: e.name || e.id }), c,
        button('Remove', () => send('ext', 'remove', e.id)));
    });
    return [note, el('div', { className: 'row' }, folder, install),
      ...(rows.length ? rows : [el('p', { textContent: tr('No extensions installed yet.') })])];
  }],
  settings: ['Settings', () => {
    const s = data.settings;
    const tile = (id, label, preview, click) => {
      const b = el('button', { type: 'button', className: s.wallpaper === id ? 'on' : '' }, preview, el('span', { textContent: tr(label) }));
      b.onclick = click;
      return b;
    };
    const walls = el('div', { className: 'walls' },
      ...WALLS.map(([id, label]) => tile(id, label, el('img', { src: thumb(id), alt: '' }), () => send('set', 'wallpaper', id))),
      tile('custom', 'Your own image or video…', el('i', {}, icon('plus')), () => send('pickWallpaper')));
    const accentHex = (s.accent || '').toLowerCase();
    const swatch = (hex, label) => {
      const b = el('button', { type: 'button', title: label, 'aria-label': label, className: accentHex === hex ? 'on' : '' });
      b.style.background = hex;
      b.onclick = () => send('set', 'accent', hex);
      return b;
    };
    const color = el('input', { type: 'color', value: s.accent });
    color.onchange = () => send('set', 'accent', color.value);
    const isPreset = ACCENTS.some(([hex]) => hex === accentHex);
    const custom = el('button', { type: 'button', title: tr('Custom'), 'aria-label': tr('Custom'), className: isPreset ? '' : 'on' });
    custom.onclick = () => color.click();
    const accents = el('div', { className: 'accents' },
      ...ACCENTS.map(([hex, label]) => swatch(hex, tr(label))), custom);
    const name = el('input', { type: 'text', value: s.name || '', maxLength: 30 });
    name.onchange = () => send('set', 'name', name.value);
    const hp = el('input', { type: 'text', value: s.homepage || '', maxLength: 2048, placeholder: tr('https://…') });
    hp.onchange = () => send('set', 'homepage', hp.value);
    const update = button(data.updating ? 'Updating…' : 'Update filter lists', () => send('updateFilters'));
    update.disabled = data.updating;
    const head = t => el('h2', { textContent: tr(t) });
    return [head('Appearance'), walls, check('motion', 'Animation', s.motion), accents, setting('accent', 'Accent color', color),
      setting('name', 'Your name', name), choice('lang', 'Language', s.lang, [['en', 'English'], ['de', 'Deutsch']]),
      head('Privacy'), check('adblock', 'Ad and tracker blocker', s.adblock),
      el('small', { textContent: data.rules.toLocaleString(lang) + ' ' + tr('filter rules loaded') }), update,
      check('httpsOnly', 'HTTPS only', s.httpsOnly), check('history', 'Save history', s.history),
      check('savePasswords', 'Offer to save passwords', s.savePasswords), button('Delete browsing data…', () => send('clearData')),
      head('General'), choice('engine', 'Search engine', s.engine, [['ddg', 'DuckDuckGo'], ['google', 'Google'], ['bing', 'Bing'], ['startpage', 'Startpage']]),
      check('restore', 'Restore tabs on start', s.restore), check('rememberClosed', 'Remember closed tabs', s.rememberClosed),
      check('autoMini', 'Automatic mini player', s.autoMini), check('', 'Start with Windows', data.startup, 'startup'),
      setting('homepage', 'Homepage', hp),
      button('Import from another browser', () => send('panel', 'import')),
      button('Browser extensions', () => send('panel', 'extensions'))];
  }],
  blocked: ['Blocked', () => [el('p', { textContent: tr('This site does not offer a secure connection, so it was not opened.') }),
    el('small', { textContent: data.blocked })]]
};

function render() {
  lang = data.settings.lang; translate();
  document.documentElement.style.setProperty('--accent', data.settings.accent);
  const home = data.view === 'home';
  if (lastView !== data.view) { lastView = data.view; for (const el of [$('#homeView'), $('#panel')]) { el.classList.remove('fadein'); void el.offsetWidth; el.classList.add('fadein'); } }
  $('#homeView').hidden = !home;
  $('#panel').hidden = home;
  $('#pause').hidden = !home;
  background(); tick();
  $('#privateNote').hidden = !data.isPrivate;
  $('#privateNote').textContent = '☾ ' + tr('History and suggestions are off here. Websites and your provider can still see your visit.');
  const sites = data.shortcuts.map(l => {
    const b = el('button', { className: 'site', title: l.url }, el('b', { textContent: (l.title[0] || '?').toUpperCase() }), el('span', { textContent: l.title }));
    b.onclick = () => send('open', l.url);
    b.oncontextmenu = e => { e.preventDefault(); send('delShortcut', l.url); };
    return b;
  });
  if (data.shortcuts.length < 8) {
    const add = el('button', { className: 'site', title: tr('Add shortcut') }, el('b', { textContent: '+' }), el('span', { textContent: tr('Add') }));
    add.onclick = shortcutForm;
    sites.push(add);
  }
  $('#quick').replaceChildren(...sites);
  $('#chips').replaceChildren(...[['download', 'Import', 'import'], ['gear', 'Settings', 'settings']].map(([i, label, panel]) => {
    const b = el('button', { type: 'button' }, icon(i), el('span', { textContent: tr(label) }));
    b.onclick = () => send('panel', panel);
    return b;
  }));
  if (home) { lastView = 'home'; return; }
  if (lastView !== data.view) filter = '';
  // Do not rebuild the notes box while the person is typing in it.
  else if (data.view === 'notes') return;
  lastView = data.view;
  const [title, build] = PANELS[data.view] || PANELS.settings;
  $('#heading').textContent = tr(title);
  const top = $('#body').scrollTop;
  $('#body').replaceChildren(...build());
  $('#body').scrollTop = top;
}

function shortcutForm() {
  const name = el('input', { type: 'text', placeholder: tr('Name'), required: true, maxLength: 40 });
  const url = el('input', { type: 'text', placeholder: tr('Address'), required: true });
  const form = el('form', { className: 'row' }, name, url, el('button', { textContent: tr('Add') }));
  form.onsubmit = e => { e.preventDefault(); send('addShortcut', name.value, url.value); };
  $('#quick').replaceChildren(form);
  name.focus();
}

$('#search').onsubmit = e => { e.preventDefault(); send('go', $('#q').value); $('#q').value = ''; };
$('#leave').onclick = () => send('leave');
$('#pause').onclick = () => send('set', 'motion', !data.settings.motion);
setInterval(() => data && tick(), 5000);
bridge && bridge.addEventListener('message', e => { if (e.data.t === 'data') { data = e.data; render(); } });
// Dropping a file onto the home view opens it as a link.
document.addEventListener('dragover', e => { if (e.dataTransfer?.types.includes('text/uri-list')) e.preventDefault(); });
document.addEventListener('drop', e => {
  const uri = e.dataTransfer?.getData('text/uri-list')?.split(/\r?\n/).find(u => u.startsWith('file:'));
  const entryPath = e.dataTransfer?.items?.[0]?.webkitGetAsEntry?.()?.fullPath;
  if (uri) { e.preventDefault(); send('open', uri.trim()); }
  else if (entryPath) { e.preventDefault(); send('open', 'file://' + entryPath.replace(/ /g, '%20')); }
});
send('ready');
