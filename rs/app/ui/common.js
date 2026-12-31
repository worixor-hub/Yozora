'use strict';
const $ = s => document.querySelector(s);
const bridge = window.chrome && window.chrome.webview;
const send = (c, a = '', b = '') => bridge && bridge.postMessage({ c, a: String(a), b: String(b) });
let lang = 'en';
const DE = {
 'Back':'Zurück','Forward':'Vor','Reload':'Neu laden','Home':'Startseite','Menu':'Menü','New tab':'Neuer Tab',
 'Search or enter address':'Suchen oder Adresse eingeben','Bookmark':'Lesezeichen','Mini player':'Mini-Player','Private':'Privat',
 'Bookmarks':'Lesezeichen','History':'Verlauf','Reading list':'Leseliste','Notes':'Notizen','Tab groups':'Tab-Gruppen',
 'Commands and tabs':'Befehle und Tabs','Settings':'Einstellungen','Nothing here yet.':'Noch nichts vorhanden.','Delete':'Löschen',
 'Delete all history':'Gesamten Verlauf löschen','Filter…':'Filtern…','Mark read':'Gelesen','Mark unread':'Ungelesen',
 'Write something…':'Schreib etwas…','Saved on this PC only.':'Nur auf diesem PC gespeichert.','Group name':'Gruppenname',
 'Save open tabs':'Offene Tabs speichern','Open':'Öffnen','Name':'Name','Address':'Adresse','Add':'Hinzufügen','Add shortcut':'Verknüpfung hinzufügen',
 'Wallpaper':'Hintergrundbild','Starfall hill':'Sternschnuppenhügel','Sakura evening':'Kirschblütenabend','Rainy window':'Regenfenster','Summer sea':'Sommermeer','Mountain meadow':'Bergwiese','Summer festival':'Sommernachtsfest',
 'Your own image or video…':'Eigenes Bild oder Video…','Animation':'Animation','Accent color':'Akzentfarbe','Language':'Sprache',
'Custom':'Eigene Farbe','Periwinkle':'Lavendel','Sky':'Himmel','Teal':'Türkis','Mint':'Minze','Amber':'Bernstein','Rose':'Rose','Orchid':'Orchidee','Ice':'Eis',
 'Search engine':'Suchmaschine','HTTPS only':'Nur HTTPS','Save history':'Verlauf speichern','Restore tabs on start':'Tabs beim Start wiederherstellen',
 'Remember closed tabs':'Geschlossene Tabs merken','Automatic mini player':'Mini-Player automatisch','Start with Windows':'Mit Windows starten',
 'Delete browsing data…':'Browserdaten löschen…','Private tab':'Privater Tab',
 'History and suggestions are off here. Websites and your provider can still see your visit.':'Verlauf und Vorschläge sind hier aus. Websites und dein Anbieter sehen den Besuch trotzdem.',
 'This site does not offer a secure connection, so it was not opened.':'Diese Seite bietet keine sichere Verbindung und wurde nicht geöffnet.',
 'Blocked':'Blockiert','Close':'Schließen','Search…':'Suchen…','Reopen closed tab':'Geschlossenen Tab öffnen','New private tab':'Neuer privater Tab',
 'Save page for later':'Seite später lesen','Pause animation':'Animation anhalten','Play animation':'Animation starten',
 'Import from another browser':'Aus anderem Browser importieren','Import':'Importieren','Importing…':'Wird importiert…',
 'Bookmarks and history are copied. Passwords and logins are never read.':'Lesezeichen und Verlauf werden kopiert. Passwörter und Anmeldungen werden nie gelesen.',
 'Bookmarks, history, the search engine and the homepage are copied. Passwords and logins are never read.':'Lesezeichen, Verlauf, die Suchmaschine und die Startseite werden kopiert. Passwörter und Anmeldungen werden nie gelesen.',
 'Homepage':'Startseite',
 'No other browser was found on this PC.':'Auf diesem PC wurde kein anderer Browser gefunden.',
 'Close the other browser first for the best result.':'Schließe den anderen Browser vorher, dann klappt es am besten.',
 'Ad and tracker blocker':'Werbe- und Tracker-Blocker','filter rules loaded':'Filterregeln geladen','Update filter lists':'Filterlisten aktualisieren','Updating…':'Wird aktualisiert…',
 'Offer to save passwords':'Passwörter speichern anbieten','Your name':'Dein Name','Good morning':'Guten Morgen','Good afternoon':'Guten Tag','Good evening':'Guten Abend',
 'Appearance':'Aussehen','Privacy':'Datenschutz','General':'Allgemein','Showing the first 300. Use the filter to find more.':'Es werden die ersten 300 angezeigt. Mit dem Filter findest du mehr.',
 'Shield on: click to allow ads on this site':'Schutz an: Klick erlaubt Werbung auf dieser Seite','Shield off: click to block ads here':'Schutz aus: Klick blockiert Werbung hier',
 'Browser extensions':'Browser-Erweiterungen','Extensions':'Erweiterungen','Extension folder…':'Erweiterungsordner…','Install':'Installieren','Remove':'Entfernen',
 'No extensions installed yet.':'Noch keine Erweiterungen installiert.',
 'Unpacked extensions (like Bitwarden) run in normal tabs on the sites profile. Point this at the folder that contains manifest.json.':'Entpackte Erweiterungen (wie Bitwarden) laufen in normalen Tabs im Sites-Profil. Zeige auf den Ordner, der manifest.json enthält.'
};
const ICONS = {
  back: 'M15 5l-7 7 7 7', forward: 'M9 5l7 7-7 7', reload: 'M20 12a8 8 0 1 1-2.4-5.7M20 4v5h-5', stop: 'M6 6l12 12M18 6L6 18',
  home: 'M4 11l8-7 8 7M6 10v10h12V10', star: 'M12 4l2.4 5 5.4.7-4 3.8 1 5.4-4.8-2.7-4.8 2.7 1-5.4-4-3.8 5.4-.7z',
  mini: 'M4 6h16v12H4zM12 12h6v4h-6z', menu: 'M4 7h16M4 12h16M4 17h16', lock: 'M7 11V8a5 5 0 0 1 10 0v3M5 11h14v9H5z',
  warn: 'M12 4l9 16H3zM12 10v4M12 17v.5', spark: 'M12 4v5M12 15v5M4 12h5M15 12h5', moon: 'M19 14A8 8 0 1 1 10 5a6.5 6.5 0 0 0 9 9z',
  shield: 'M12 3l8 3v6c0 5-3.5 7.8-8 9-4.5-1.2-8-4-8-9V6z', plus: 'M12 5v14M5 12h14', close: 'M7 7l10 10M17 7L7 17',
  sound: 'M4 10v4h4l5 4V6l-5 4zM16 9a4 4 0 0 1 0 6', muted: 'M4 10v4h4l5 4V6l-5 4zM16 10l5 4M21 10l-5 4',
  pin: 'M9 4h6l-1 6 3 3H7l3-3zM12 13v7', arrow: 'M5 12h14M13 6l6 6-6 6', pause: 'M9 6v12M15 6v12', play: 'M8 5l11 7-11 7z',
  download: 'M12 4v11M7 10l5 5 5-5M5 20h14', gear: 'M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4'
};
function icon(name) {
  const ns = 'http://www.w3.org/2000/svg';
  const s = document.createElementNS(ns, 'svg'), p = document.createElementNS(ns, 'path');
  s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('class', 'i i-' + name); p.setAttribute('d', ICONS[name]); s.append(p);
  return s;
}
const tr = s => lang === 'de' && DE[s] || s;
function el(tag, props, ...kids) {
  const n = document.createElement(tag);
  Object.assign(n, props || {});
  n.append(...kids.filter(k => k !== null && k !== undefined));
  return n;
}
function reducedMotion(){ return window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches; }
function translate() {
  document.documentElement.lang = lang;
  for (const n of document.querySelectorAll('[data-title]')) n.title = tr(n.dataset.title);
  for (const n of document.querySelectorAll('[data-ph]')) n.placeholder = tr(n.dataset.ph);
}
