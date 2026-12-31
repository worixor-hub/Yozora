//! Reads bookmarks and history from other browsers on this PC (port of Import.cs).
//! Passwords are decrypted in memory only, on request.
//! SQLite databases are copied to a temp directory first, so a running source
//! browser and WAL files cannot corrupt anything.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;
use yozora_core::{nav, Data, Link, MAX_HISTORY};

/// C# Import.cs Limit — full history/bookmark queries.
const LIMIT: i64 = 5000;
/// C# Import.cs top lists — "LIMIT 60" on both visit_count DESC queries.
const TOP_LIMIT: i64 = 60;

type BoxResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub folder: PathBuf,
    pub firefox: bool,
}

/// One decrypted Chromium login. Never persisted by Yozora.
#[derive(Clone, Debug)]
pub struct PasswordEntry {
    pub url: String,
    pub user: String,
    pub password: String,
}

#[derive(Default, Debug)]
pub struct Imported {
    pub bookmarks: Vec<Link>,
    pub history: Vec<Link>,
    pub top: Vec<Link>,
    pub errors: Vec<String>,
    /// Night task 7: default search engine key of the source profile (ddg/google/bing/startpage).
    pub engine: Option<String>,
    /// Night task 7: homepage URL of the source profile, http(s)/file only.
    pub homepage: Option<String>,
    /// Decrypted Chromium passwords (in memory only).
    pub passwords: Vec<PasswordEntry>,
}

/// Detects installed browser profiles. Read-only directory scan.
pub fn find(local: &Path, roaming: &Path) -> Vec<Source> {
    let mut found = Vec::new();
    let chromium = [
        ("Brave", "BraveSoftware/Brave-Browser/User Data"),
        ("Chrome", "Google/Chrome/User Data"),
        ("Edge", "Microsoft/Edge/User Data"),
        ("Vivaldi", "Vivaldi/User Data"),
    ];
    for (browser, rel) in chromium {
        let root = local.join(rel);
        let Ok(entries) = fs::read_dir(&root) else { continue };
        for dir in entries.filter_map(|e| e.ok()) {
            let path = dir.path();
            if !path.is_dir() { continue; }
            let name = dir.file_name().to_string_lossy().into_owned();
            if name != "Default" && !name.starts_with("Profile ") { continue; }
            let has_data = path.join("Bookmarks").exists() || path.join("History").exists();
            if has_data {
                found.push(Source { name: format!("{} – {}", browser, name), folder: path, firefox: false });
            }
        }
    }
    let ff = roaming.join("Mozilla/Firefox/Profiles");
    if let Ok(entries) = fs::read_dir(&ff) {
        for dir in entries.filter_map(|e| e.ok()) {
            let path = dir.path();
            if path.join("places.sqlite").exists() {
                found.push(Source {
                    name: format!("Firefox – {}", dir.file_name().to_string_lossy()),
                    folder: path,
                    firefox: true,
                });
            }
        }
    }
    found
}

pub fn read(s: &Source, bookmarks: bool, history: bool) -> Imported {
    read_opts(s, bookmarks, history, false, false, false)
}

/// Night task 7: like read() but can also pull the source's default search
/// engine and homepage when the flags are set.
pub fn read_opts(s: &Source, bookmarks: bool, history: bool, engine: bool, homepage: bool, passwords: bool) -> Imported {
    let mut r = Imported::default();
    if !s.firefox {
        if bookmarks {
            let res = chromium_bookmarks(&s.folder.join("Bookmarks"), &mut r.bookmarks);
            record(&mut r, res);
        }
        if history {
            let res = with_copy(&s.folder.join("History"), |db| {
                query(db,
                    "SELECT url,title,last_visit_time FROM urls WHERE hidden=0 ORDER BY last_visit_time DESC LIMIT ?",
                    LIMIT, &mut r.history, chromium_ms)?;
                query(db,
                    "SELECT url,title,last_visit_time FROM urls WHERE hidden=0 ORDER BY visit_count DESC LIMIT ?",
                    TOP_LIMIT, &mut r.top, chromium_ms)
            });
            record(&mut r, res);
        }
        if engine {
            // Chromium default search engine: default_search_provider_data.template_url_data.url
            // in "Secure Preferences", falling back to "Preferences". The "Web Data"
            // keywords table is NOT used: its first enabled row is not the default.
            let url = default_search_url(&s.folder);
            if let Some(url) = url {
                if let Some(key) = engine_from_url(&url) {
                    r.engine = Some(key);
                }
            }
        }
        if homepage {
            if let Some(hp) = chromium_homepage(&s.folder) {
                r.homepage = Some(hp);
            }
        }
        if passwords {
            let res = chromium_passwords(&s.folder, &mut r.passwords);
            record(&mut r, res);
        }
    } else {
        let prefs = db_prefs_text(s);
        let res = with_copy(&s.folder.join("places.sqlite"), |db| {
            if bookmarks {
                query(db,
                    "SELECT p.url,b.title,b.dateAdded FROM moz_bookmarks b JOIN moz_places p ON b.fk=p.id \
                     WHERE b.type=1 ORDER BY b.dateAdded LIMIT ?",
                    LIMIT, &mut r.bookmarks, firefox_ms)?;
            }
            if history {
                query(db,
                    "SELECT url,title,last_visit_date FROM moz_places WHERE last_visit_date IS NOT NULL \
                     ORDER BY last_visit_date DESC LIMIT ?",
                    LIMIT, &mut r.history, firefox_ms)?;
                query(db,
                    "SELECT url,title,last_visit_date FROM moz_places WHERE last_visit_date IS NOT NULL \
                     ORDER BY visit_count DESC LIMIT ?",
                    TOP_LIMIT, &mut r.top, firefox_ms)?;
            }
            if engine {
                let name = pref_value(&prefs, "browser.search.order.1")
                    .or_else(|| pref_value(&prefs, "browser.search.defaultengine"));
                if let Some(name) = name {
                    r.engine = engine_from_name(&name);
                }
            }
            if homepage {
                if let Some(hp) = pref_value(&prefs, "browser.startup.homepage") {
                    if usable_homepage(&hp) {
                        r.homepage = Some(hp);
                    }
                }
            }
            Ok(())
        });
        record(&mut r, res);
    }
    r
}

/// Reads the profile's prefs.js (UTF-8 or UTF-16, BOM or not). Empty when missing.
fn db_prefs_text(s: &Source) -> String {
    let file = s.folder.join("prefs.js");
    let Ok(bytes) = fs::read(&file) else { return String::new() };
    match bytes.first() {
        Some(0xFF) if bytes.get(1) == Some(&0xFE) => String::from_utf16_lossy(
            &bytes[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect::<Vec<u16>>(),
        ),
        Some(0xFE) if bytes.get(1) == Some(&0xFF) => String::from_utf16_lossy(
            &bytes[2..].chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect::<Vec<u16>>(),
        ),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// One `user_pref("key", "value");` line out of prefs.js text.
fn pref_value(text: &str, key: &str) -> Option<String> {
    let needle = format!("user_pref(\"{}\", \"", key);
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let end = rest.find("\"")?;
    Some(rest[..end].to_string())
}

/// Chromium default search engine URL: Secure Preferences first, then Preferences.
fn default_search_url(folder: &Path) -> Option<String> {
    for name in ["Secure Preferences", "Preferences"] {
        let Ok(text) = fs::read_to_string(folder.join(name)) else { continue };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let url = v.get("default_search_provider_data")
            .and_then(|d| d.get("template_url_data"))
            .and_then(|u| u.get("url"))
            .and_then(|u| u.as_str())?;
        let url = url.trim().to_string();
        if !url.is_empty() {
            return Some(url);
        }
    }
    None
}

/// Chromium Preferences file -> homepage URL, when one is actually set.
fn chromium_homepage(folder: &Path) -> Option<String> {
    let text = fs::read_to_string(folder.join("Preferences")).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let v: Value = serde_json::from_str(text).ok()?;
    if v.get("homepage_is_newtabpage").and_then(|x| x.as_bool()).unwrap_or(false) {
        return None;
    }
    let hp = v.get("homepage")?.as_str()?.trim().to_string();
    usable_homepage(&hp).then_some(hp)
}

/// http(s)/file homepage only — about:home, chrome://newtab etc. are skipped.
fn usable_homepage(hp: &str) -> bool {
    hp.starts_with("http://") || hp.starts_with("https://") || hp.starts_with("file:///")
}

/// Maps a Chromium keyword URL (…?q={searchTerms}) onto a Yozora engine key.
fn engine_from_url(url: &str) -> Option<String> {
    let u = url.to_ascii_lowercase();
    if u.contains("duckduckgo.com") { return Some("ddg".into()); }
    if u.contains("bing.com") { return Some("bing".into()); }
    if u.contains("startpage.com") { return Some("startpage".into()); }
    if u.contains("google.") { return Some("google".into()); }
    None
}

/// Maps a Firefox engine name (browser.search.order.1) onto a Yozora engine key.
fn engine_from_name(name: &str) -> Option<String> {
    let n = name.to_ascii_lowercase();
    if n.contains("duckduckgo") || n.contains("ddg") { return Some("ddg".into()); }
    if n.contains("bing") { return Some("bing".into()); }
    if n.contains("startpage") { return Some("startpage".into()); }
    if n.contains("google") { return Some("google".into()); }
    None
}

/// Chromium passwords: Login Data `logins` rows decrypted with the profile's
/// DPAPI-protected master key (Local State os_crypt.encrypted_key) via AES-256-GCM.
fn chromium_passwords(folder: &Path, out: &mut Vec<PasswordEntry>) -> BoxResult<()> {
    let key = chromium_master_key(folder)?;
    with_copy(&folder.join("Login Data"), |db| {
        // Newer Chromium schemas renamed `username` to `username_element`; probe first.
        let mut col_stmt = db.prepare("SELECT name FROM pragma_table_info('logins') WHERE name IN ('username', 'username_element')")?;
        let cols: Vec<String> = col_stmt.query_map([], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
        let user_col = if cols.iter().any(|c| c == "username_element") { "username_element" } else { "username" };
        let mut stmt = db.prepare(&format!("SELECT origin_url, {user_col}, password_value FROM logins WHERE password_value IS NOT NULL AND length(password_value) > 0"))?;
        let rows = stmt.query_map([], |row| {
            let url: String = row.get(0)?;
            let user: String = row.get(1)?;
            let blob: Vec<u8> = row.get(2)?;
            Ok((url, user, blob))
        })?;
        for row in rows {
            let (url, user, blob) = row?;
            if let Some(pw) = decrypt_gcm(&key, &blob) {
                out.push(PasswordEntry { url, user, password: pw });
            }
        }
        Ok(())
    })?;
    Ok(())
}

fn chromium_master_key(folder: &Path) -> BoxResult<Vec<u8>> {
    let local_state = folder.parent().map(|p| p.join("Local State"))
        .ok_or(Box::new(std::io::Error::new(std::io::ErrorKind::NotFound, "no parent for Local State")) as Box<dyn std::error::Error>)?;
    let text = fs::read_to_string(&local_state)?;
    let v: Value = serde_json::from_str(&text)?;
    let b64 = v["os_crypt"]["encrypted_key"].as_str()
        .ok_or(Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, "no os_crypt.encrypted_key")) as Box<dyn std::error::Error>)?;
    use base64::Engine;
    let raw = base64::engine::general_purpose::STANDARD.decode(b64)?;
    if raw.len() < 5 || &raw[..5] != b"DPAPI" {
        return Err(Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, "encrypted_key is not DPAPI")));
    }
    if cfg!(windows) {
        dpapi_decrypt(&raw[5..])
    } else {
        Err(Box::new(std::io::Error::new(std::io::ErrorKind::Unsupported, "password decryption is Windows-only")))
    }
}

#[cfg(windows)]
fn dpapi_decrypt(data: &[u8]) -> BoxResult<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut _ };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptUnprotectData(&input, None, None, None, None, 0, &mut output)?; }
    let out = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    Ok(out)
}

/// v10/v11 AES-256-GCM blob: prefix(3) || nonce(12) || ciphertext || tag(16).
fn decrypt_gcm(key: &[u8], blob: &[u8]) -> Option<String> {
    use aes_gcm::{aead::{Aead, KeyInit}, Aes256Gcm};
    if blob.len() < 31 || (&blob[..3] != b"v10" && &blob[..3] != b"v11") { return None; }
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let nonce = aes_gcm::aead::generic_array::GenericArray::from_slice(&blob[3..15]);
    let pt = cipher.decrypt(&nonce, &blob[15..]).ok()?;
    String::from_utf8(pt).ok()
}

/// Parse a Chromium password export CSV (header: name,url,username,password).
/// Tolerates quoted fields and rows without a header. Returns entries in order.
pub fn parse_password_csv(text: &str) -> Vec<PasswordEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() { continue; }
        let fields = split_csv_line(line);
        if fields.len() < 4 { continue; }
        // Header row: skip when the url field is literally "url".
        if fields[1].eq_ignore_ascii_case("url") && fields[2].eq_ignore_ascii_case("username") { continue; }
        out.push(PasswordEntry { url: fields[1].clone(), user: fields[2].clone(), password: fields[3].clone() });
    }
    out
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if in_quotes && chars.peek() == Some(&'"') => { chars.next(); cur.push('"'); }
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => { fields.push(std::mem::take(&mut cur)); }
            _ => cur.push(c),
        }
    }
    fields.push(cur);
    fields
}

fn record<T>(r: &mut Imported, res: BoxResult<T>) {
    if let Err(e) = res {
        r.errors.push(e.to_string());
    }
}

/// Chromium epoch (micros since 1601) -> unix millis.
fn chromium_ms(t: i64) -> i64 { t / 1000 - 11_644_473_600_000 }
/// Firefox epoch (micros since 1970) -> unix millis.
fn firefox_ms(t: i64) -> i64 { t / 1000 }

/// The other browser may be running, so work on a temporary copy that is removed afterwards.
fn with_copy(file: &Path, use_db: impl FnOnce(&Connection) -> BoxResult<()>) -> BoxResult<()> {
    if !file.exists() { return Ok(()); }
    let dir = std::env::temp_dir().join(format!("yozora-import-{}", rand_tag()));
    fs::create_dir_all(&dir)?;
    let result: BoxResult<()> = (|| -> BoxResult<()> {
        let copy = dir.join("db");
        for suffix in ["", "-wal", "-journal"] {
            let from = PathBuf::from(format!("{}{}", file.display(), suffix));
            if from.exists() {
                // C# WithCopy opens the source with FileShare.ReadWrite | FileShare.Delete
                // so a running browser cannot hold an exclusive lock.
                copy_shared(&from, format!("{}{}", copy.display(), suffix))?;
            }
        }
        let conn = Connection::open(&copy)?;
        use_db(&conn)
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

#[cfg(windows)]
/// C# WithCopy: FileStream(file + suffix, FileMode.Open, FileAccess.Read,
/// FileShare.ReadWrite | FileShare.Delete). std::fs::copy opens read-only with no
/// share mode, so a running source browser can block it; CreateFileW sets the shares.
fn copy_shared(from: &Path, to: impl AsRef<Path>) -> BoxResult<()> {
    use std::io::Write;
    use windows::Win32::{
        Foundation::{CloseHandle, GENERIC_READ},
        Storage::FileSystem::{
            CreateFileW,
            ReadFile,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_DELETE,
            FILE_SHARE_MODE,
            FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        },
    };
    // NUL-terminated UTF-16 path that outlives the call.
    let wide: Vec<u16> = from.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    let src = unsafe {
        CreateFileW(
            windows::core::PCWSTR::from_raw(wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0),
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )?
    };
    let result: BoxResult<()> = (|| {
        let mut dst = fs::File::create(to)?;
        // 64 KB chunks; the DBs are small and this keeps it simple.
        let mut buf = vec![0u8; 65_536];
        loop {
            let mut read = 0u32;
            unsafe { ReadFile(src, Some(&mut buf[..]), Some(&mut read), None) }?;
            if read == 0 { break; }
            dst.write_all(&buf[..read as usize])?;
        }
        Ok(())
    })();
    unsafe { let _ = CloseHandle(src); }
    result
}

#[cfg(not(windows))]
fn copy_shared(from: &Path, to: impl AsRef<Path>) -> BoxResult<()> {
    fs::copy(from, to)?;
    Ok(())
}

fn rand_tag() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    format!("{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos())
}

fn query(db: &Connection, sql: &str, limit: i64, into: &mut Vec<Link>, to_ms: impl Fn(i64) -> i64) -> BoxResult<()> {
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query_map([limit], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?.unwrap_or_default(), row.get::<_, i64>(2).unwrap_or(0)))
    })?;
    for row in rows.by_ref() {
        let (url, title, time) = row?;
        if nav::allowed(&url) {
            into.push(Link { url, title, time: to_ms(time), read: false });
        }
    }
    Ok(())
}

fn chromium_bookmarks(file: &Path, into: &mut Vec<Link>) -> BoxResult<()> {
    if !file.exists() { return Ok(()); }
    let text = fs::read_to_string(file)?;
    let v: Value = serde_json::from_str(&text)?;
    let Some(roots) = v.get("roots").and_then(|r| r.as_object()) else { return Ok(()); };
    for (_, node) in roots {
        walk(node, into, 0);
    }
    Ok(())
}

fn walk(node: &Value, into: &mut Vec<Link>, depth: usize) {
    if depth > 500 || into.len() as i64 >= LIMIT { return; }
    let Some(obj) = node.as_object() else { return };
    if obj.get("type").and_then(|t| t.as_str()) == Some("url") {
        if let Some(url) = obj.get("url").and_then(|u| u.as_str()) {
            if nav::allowed(url) {
                let title = obj.get("name").and_then(|n| n.as_str()).unwrap_or("");
                into.push(Link { title: title.into(), url: url.into(), time: 0, read: false });
            }
        }
    }
    if let Some(children) = obj.get("children").and_then(|c| c.as_array()) {
        for c in children { walk(c, into, depth + 1); }
    }
}

/// Adds what is not there yet. Returns (new bookmarks, new history entries).
pub fn merge(d: &mut Data, r: Imported) -> (usize, usize) {
    let mut have: HashSet<String> = d.bookmarks.iter().map(|l| l.url.clone()).collect();
    let mut b = 0;
    for l in r.bookmarks {
        if have.insert(l.url.clone()) { d.bookmarks.push(l); b += 1; }
    }
    let mut have: HashSet<String> = d.history.iter().map(|l| l.url.clone()).collect();
    let mut h = 0;
    for l in r.history {
        if have.insert(l.url.clone()) { d.history.push(l); h += 1; }
    }
    d.history.sort_by(|x, y| y.time.cmp(&x.time));
    if d.history.len() > MAX_HISTORY { d.history.truncate(MAX_HISTORY); }

    let mut hosts: HashSet<String> = d.shortcuts.iter().filter_map(|l| url_host(&l.url)).collect();
    for l in &r.top {
        if d.shortcuts.len() >= 8 { break; }
        let Some((scheme, host)) = url_scheme_host(&l.url) else { continue };
        if !hosts.insert(host.clone()) { continue; }
        let name = host.strip_prefix("www.").unwrap_or(&host).to_string();
        d.shortcuts.push(Link { title: name, url: format!("{}://{}/", scheme, host), time: 0, read: false });
    }
    (b, h)
}

fn url_host(url: &str) -> Option<String> {
    url_scheme_host(url).map(|(_, h)| h)
}

fn url_scheme_host(url: &str) -> Option<(String, String)> {
    let u = url::Url::parse(url).ok()?;
    Some((u.scheme().to_string(), u.host_str()?.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds the same fake Brave + Firefox profiles as source/tests/fixture.py.
    fn fixture(root: &Path) {
        let brave = root.join("local/BraveSoftware/Brave-Browser/User Data/Default");
        let ff = root.join("roaming/Mozilla/Firefox/Profiles/abc.default");
        fs::create_dir_all(&brave).unwrap();
        fs::create_dir_all(&ff).unwrap();

        // Brave bookmarks (Grüße / B / javascript: bad one)
        fs::write(brave.join("Bookmarks"), r#"{"roots":{"bookmark_bar":{"type":"folder","children":[
            {"type":"url","name":"Gr\u00fc\u00dfe","url":"https://a.example/"},
            {"type":"folder","children":[{"type":"url","name":"B","url":"https://b.example/x"}]},
            {"type":"url","name":"bad","url":"javascript:alert(1)"}]}}}"#).unwrap();

        let ct = |ms: i64| (ms + 11_644_473_600_000) * 1000;
        let conn = Connection::open(brave.join("History")).unwrap();
        conn.execute_batch("create table urls(url text,title text,visit_count int,last_visit_time int,hidden int)")
            .unwrap();
        conn.execute("insert into urls values(?,?,?,?,?)", rusqlite::params![
            "https://a.example/", "A", 9i64, ct(1_700_000_000_000), 0i64]).unwrap();
        conn.execute("insert into urls values(?,?,?,?,?)", rusqlite::params![
            "https://c.example/", "C", 2i64, ct(1_600_000_000_000), 0i64]).unwrap();
        conn.execute("insert into urls values(?,?,?,?,?)", rusqlite::params![
            "https://hidden.example/", "H", 1i64, ct(1), 1i64]).unwrap();

        let conn = Connection::open(ff.join("places.sqlite")).unwrap();
        conn.execute_batch(
            "create table moz_places(id integer primary key,url text,title text,visit_count int,last_visit_date int);
             create table moz_bookmarks(fk int,title text,dateAdded int,type int)")
            .unwrap();
        conn.execute("insert into moz_places values(1,?,?,?,?)", rusqlite::params![
            "https://f.example/", "F", 3i64, 1_650_000_000_000_000i64]).unwrap();
        conn.execute("insert into moz_bookmarks values(?,?,?,?)", rusqlite::params![
            1i64, "F", 1_650_000_000_000_000i64, 1i64]).unwrap();
    }

    #[test]
    fn import_bookmarks_and_history() {
        let root = std::env::temp_dir().join(format!("yz-import-test-{}", rand_tag()));
        fixture(&root);

        let found = find(&root.join("local"), &root.join("roaming"));
        assert_eq!(found.len(), 2, "sources found");

        let mut data = Data::default();
        for src in &found {
            let r = read(src, true, true);
            assert!(r.errors.is_empty(), "no errors {}: {:?}", src.name, r.errors);
            let (b, h) = merge(&mut data, Imported { bookmarks: r.bookmarks.clone(), history: r.history.clone(), top: r.top.clone(), errors: vec![], ..Default::default() });
            let want = if src.firefox { 1 } else { 2 };
            assert_eq!(b, want, "new bookmarks {}", src.name);
            assert_eq!(h, want, "new history {}", src.name);
            // Second merge adds nothing (dedup).
            let r2 = read(src, true, true);
            let (b2, h2) = merge(&mut data, Imported { bookmarks: r2.bookmarks.clone(), history: r2.history.clone(), top: r2.top.clone(), errors: vec![], ..Default::default() });
            assert_eq!(b2 + h2, 0, "no duplicates {}", src.name);
        }

        assert_eq!(data.bookmarks[0].title, "Grüße", "unicode title");
        let hn = data.history.iter().find(|l| l.url == "https://a.example/").unwrap();
        assert_eq!(hn.time, 1_700_000_000_000, "chromium time");
        assert!(!data.shortcuts.is_empty() && data.shortcuts.len() <= 8, "home shortcuts");

        fs::remove_dir_all(&root).ok();
    }

    /// Night task 7: search engine + homepage switches for both profile kinds.
    #[test]
    fn import_engine_and_homepage() {
        let root = std::env::temp_dir().join(format!("yz-import-opts-{}", rand_tag()));
        let brave = root.join("local/BraveSoftware/Brave-Browser/User Data/Default");
        let ff = root.join("roaming/Mozilla/Firefox/Profiles/abc.default");
        fs::create_dir_all(&brave).unwrap();
        fs::create_dir_all(&ff).unwrap();

        // Chromium: Preferences homepage, Secure Preferences default search engine.
        fs::write(brave.join("Bookmarks"), "{}").unwrap(); // find() looks for these
        fs::write(brave.join("History"), "").unwrap();
        fs::write(brave.join("Preferences"),
            r#"{"homepage":"https://example.org/start","homepage_is_newtabpage":false}"#).unwrap();
        fs::write(brave.join("Secure Preferences"), r#"{"default_search_provider_data":
            {"template_url_data":{"url":"https://duckduckgo.com/?q={searchTerms}"}}}"#).unwrap();
        // A "Web Data" table with a DIFFERENT engine first: proves the keywords table
        // is no longer the source (the old code would have read "bing" from here).
        let conn = Connection::open(brave.join("Web Data")).unwrap();
        conn.execute_batch("create table keywords(keyword text,url text,enabled int)").unwrap();
        conn.execute("insert into keywords values(?,?,?)", rusqlite::params![
            "b", "https://www.bing.com/search?q={searchTerms}", 1i64]).unwrap();

        // Firefox: prefs.js with homepage + order.1 engine; places.sqlite for find().
        Connection::open(ff.join("places.sqlite")).unwrap();
        fs::write(ff.join("prefs.js"),
            "user_pref(\"browser.startup.homepage\", \"https://firefox.example/home\");\n\
             user_pref(\"browser.search.order.1\", \"ddg\");\n").unwrap();

        let found = find(&root.join("local"), &root.join("roaming"));
        assert_eq!(found.len(), 2);
        for src in &found {
            let r = read_opts(src, false, false, true, true, false);
            assert!(r.errors.is_empty(), "no errors {}: {:?}", src.name, r.errors);
            let hp = r.homepage.as_deref().unwrap_or_else(|| panic!("homepage {}", src.name));
            assert!(hp.starts_with("https://"), "homepage scheme {}", src.name);
            let eng = r.engine.as_deref().unwrap_or_else(|| panic!("engine {}", src.name));
            assert!(!eng.is_empty(), "engine {}", src.name);
        }
        let chrom = found.iter().find(|s| !s.firefox).unwrap();
        let r = read_opts(chrom, false, false, true, true, false);
        assert_eq!(r.engine.as_deref(), Some("ddg"), "chromium engine (default, not keywords)");
        assert_eq!(r.homepage.as_deref(), Some("https://example.org/start"), "chromium homepage");

        let firefox = found.iter().find(|s| s.firefox).unwrap();
        let r = read_opts(firefox, false, false, true, true, false);
        assert_eq!(r.engine.as_deref(), Some("ddg"), "firefox engine");
        assert_eq!(r.homepage.as_deref(), Some("https://firefox.example/home"), "firefox homepage");

        // Flags off -> nothing extra read.
        let r = read(chrom, false, false);
        assert!(r.engine.is_none() && r.homepage.is_none(), "plain read stays empty");

        fs::remove_dir_all(&root).ok();
    }
}