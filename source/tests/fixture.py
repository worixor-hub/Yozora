# Builds small fake Brave and Firefox profiles for the importer test.
import json, os, sqlite3, shutil, pathlib
root = pathlib.Path(__file__).resolve().parent / 'fixture'
shutil.rmtree(root, ignore_errors=True)
brave = root / 'local/BraveSoftware/Brave-Browser/User Data/Default'
ff = root / 'roaming/Mozilla/Firefox/Profiles/abc.default'
brave.mkdir(parents=True); ff.mkdir(parents=True)
url = lambda n, u: {'type': 'url', 'name': n, 'url': u}
(brave / 'Bookmarks').write_text(json.dumps({'roots': {'bookmark_bar': {'type': 'folder', 'children': [
    url('Grüße', 'https://a.example/'), {'type': 'folder', 'children': [url('B', 'https://b.example/x')]},
    url('bad', 'javascript:alert(1)')]}}}), encoding='utf-8')
chrome_time = lambda ms: (ms + 11644473600000) * 1000
db = sqlite3.connect(brave / 'History')
db.execute('create table urls(url text,title text,visit_count int,last_visit_time int,hidden int)')
db.executemany('insert into urls values(?,?,?,?,?)', [('https://a.example/', 'A', 9, chrome_time(1700000000000), 0),
    ('https://c.example/', 'C', 2, chrome_time(1600000000000), 0), ('https://hidden.example/', 'H', 1, chrome_time(1), 1)])
db.commit(); db.close()
db = sqlite3.connect(ff / 'places.sqlite')
db.execute('create table moz_places(id integer primary key,url text,title text,visit_count int,last_visit_date int)')
db.execute('create table moz_bookmarks(fk int,title text,dateAdded int,type int)')
db.execute("insert into moz_places values(1,'https://f.example/','F',3,1650000000000000)")
db.execute("insert into moz_bookmarks values(1,'F',1650000000000000,1)")
db.commit(); db.close()
