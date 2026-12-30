//! Local data model and persistence (port of Store.cs).
//! Written atomically as JSON under %LOCALAPPDATA%\Yozora, same schema as the C# build.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const MAX_HISTORY: usize = 5000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub time: i64,
    #[serde(default)]
    pub read: bool,
}

impl Link {
    pub fn new(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self { title: title.into(), url: url.into(), time: now(), read: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Group {
    pub name: String,
    #[serde(default)]
    pub pages: Vec<Link>,
}

/// A saved session tab / closed-tab entry.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Saved {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
}

/// JSON field names match the C# JavaScriptSerializer output verbatim (camelCase).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub lang: String,
    pub engine: String,
    /// Night task 7: homepage URL opened by the Home button (empty = built-in home pane).
    pub homepage: String,
    pub wallpaper: String,
    #[serde(rename = "customFile")]
    pub custom_file: String,
    pub accent: String,
    pub motion: bool,
    #[serde(rename = "httpsOnly")]
    pub https_only: bool,
    pub history: bool,
    pub restore: bool,
    #[serde(rename = "rememberClosed")]
    pub remember_closed: bool,
    #[serde(rename = "autoMini")]
    pub auto_mini: bool,
    pub adblock: bool,
    #[serde(rename = "allowAds")]
    pub allow_ads: Vec<String>,
    #[serde(rename = "savePasswords")]
    pub save_passwords: bool,
    pub name: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: "en".into(),
            engine: "ddg".into(),
            homepage: String::new(),
            wallpaper: "starfall".into(),
            custom_file: String::new(),
            accent: "#9db4ff".into(),
            motion: true,
            https_only: true,
            history: true,
            restore: true,
            remember_closed: true,
            auto_mini: false,
            adblock: true,
            allow_ads: Vec::new(),
            save_passwords: false,
            name: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Data {
    pub settings: Settings,
    pub bookmarks: Vec<Link>,
    pub history: Vec<Link>,
    pub reading: Vec<Link>,
    pub shortcuts: Vec<Link>,
    pub groups: Vec<Group>,
    pub session: Vec<Saved>,
    pub notes: String,
}

/// MoveFileExW(tmp, dst, MOVEFILE_REPLACE_EXISTING) — the NTFS-atomic equivalent
/// of C# File.Replace. On Windows an error propagates to save()'s caller (the old
/// data.json stays untouched; a stray data.json.tmp may remain). The non-Windows
/// build keeps the old remove+rename behavior.
#[cfg(windows)]
fn replace_file_w(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

    fn wide(p: &Path) -> Vec<u16> {
        let mut v: Vec<u16> = p.as_os_str().encode_wide().collect();
        v.push(0);
        v
    }
    unsafe {
        MoveFileExW(
            windows::core::PCWSTR(wide(tmp).as_ptr()),
            windows::core::PCWSTR(wide(dst).as_ptr()),
            MOVEFILE_REPLACE_EXISTING,
        )?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_file_w(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    if dst.exists() {
        fs::remove_file(dst)?;
    }
    fs::rename(tmp, dst)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub struct Store {
    pub folder: PathBuf,
    pub data: Data,
    file: PathBuf,
}

impl Store {
    pub fn open(folder: impl AsRef<Path>) -> std::io::Result<Self> {
        let folder = folder.as_ref().to_path_buf();
        fs::create_dir_all(&folder)?;
        let file = folder.join("data.json");
        let mut store = Self { folder, data: Data::default(), file };
        store.load()?;
        Ok(store)
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    fn load(&mut self) -> std::io::Result<()> {
        if !self.file.exists() {
            return Ok(());
        }
        let text = fs::read_to_string(&self.file)?;
        match serde_json::from_str::<Data>(&text) {
            Ok(d) => self.data = d,
            Err(_) => {
                // Keep the unreadable file for recovery instead of overwriting it:
                // data.json.broken-<ticks>, exactly like the C# build.
                let broken = format!("{}.broken-{}", self.file.display(), now());
                let _ = fs::copy(&self.file, &broken);
            }
        }
        Ok(())
    }

    pub fn save(&self) -> std::io::Result<()> {
        let json = serde_json::to_string(&self.data).unwrap_or_default();
        // Atomic replace, port of Store.cs Save(): write tmp, flush to disk,
        // then File.Replace (MoveFileExW REPLACE_EXISTING — one atomic step on
        // NTFS) when the target exists, else plain rename. The old code did
        // remove_file + rename, leaving a window where data.json didn't exist.
        let tmp = self.file.with_extension("json.tmp");
        {
            use std::io::Write;
            let mut f = fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?; // flush before the replace so a crash can't leave an empty target
        }
        if self.file.exists() {
            replace_file_w(&tmp, &self.file)?;
        } else {
            fs::rename(&tmp, &self.file)?;
        }
        Ok(())
    }

    pub fn visit(&mut self, url: &str, title: &str) {
        if !self.data.settings.history || !crate::nav::allowed(url) {
            return;
        }
        self.data.history.retain(|h| h.url != url);
        self.data.history.insert(0, Link { title: title.into(), url: url.into(), time: now(), read: false });
        if self.data.history.len() > MAX_HISTORY {
            self.data.history.truncate(MAX_HISTORY);
        }
    }

    /// Bookmark toggle. Returns true when added, false when removed.
    pub fn toggle(list: &mut Vec<Link>, url: &str, title: &str) -> bool {
        let before = list.len();
        list.retain(|l| l.url != url);
        if list.len() < before {
            return false;
        }
        list.insert(0, Link::new(url, title));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yz-core-test-{}-{}", tag, now()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn persistence_roundtrip() {
        let dir = tempdir("roundtrip");
        let mut s = Store::open(&dir).unwrap();
        for i in 0..MAX_HISTORY + 100 {
            s.visit(&format!("https://example.com/{}", i), &format!("t{}", i));
        }
        assert_eq!(s.data.history.len(), MAX_HISTORY, "history limit");
        s.data.notes = "Grüße".into();
        s.data.settings.lang = "de".into();
        Store::toggle(&mut s.data.bookmarks, "https://a.example/", "a");
        s.save().unwrap();
        s.save().unwrap();

        let r = Store::open(&dir).unwrap();
        assert_eq!(r.data.notes, "Grüße");
        assert_eq!(r.data.settings.lang, "de");
        assert_eq!(r.data.bookmarks.len(), 1);
        let mut bm = r.data.bookmarks.clone();
        assert!(!Store::toggle(&mut bm, "https://a.example/", "a"), "toggle off");

        // Corrupt file starts clean but is kept for recovery.
        fs::write(r.file(), b"{broken").unwrap();
        let c = Store::open(&dir).unwrap();
        assert_eq!(c.data.bookmarks.len(), 0, "corrupt file starts clean");
        let kept = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains(".broken-"));
        assert!(kept, "corrupt file kept");

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn toggle_semantics() {
        let mut list = Vec::new();
        assert!(Store::toggle(&mut list, "https://x.example/", "x"));
        assert_eq!(list.len(), 1);
        assert!(!Store::toggle(&mut list, "https://x.example/", "x"));
        assert!(list.is_empty());
    }

    #[test]
    fn missing_file_starts_clean() {
        let dir = tempdir("missing");
        let s = Store::open(&dir).unwrap();
        assert_eq!(s.data.settings.lang, "en");
        assert!(s.data.history.is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn camel_case_json_compat() {
        // The user's real data.json (written by the C# build) must parse unchanged.
        let json = r##"{"settings":{"lang":"en","engine":"google","wallpaper":"rain","customFile":"","accent":"#9db4ff","motion":true,"httpsOnly":true,"history":true,"restore":true,"rememberClosed":true,"autoMini":false},"bookmarks":[],"history":[{"title":"HN","url":"https://news.ycombinator.com/","time":1798388538337,"read":false}],"reading":[],"shortcuts":[],"groups":[],"session":[],"notes":""}"##;
        let d: Data = serde_json::from_str(json).unwrap();
        assert_eq!(d.settings.engine, "google");
        assert_eq!(d.history.len(), 1);
        // And re-serializes with the same camelCase keys.
        let out = serde_json::to_string(&d).unwrap();
        assert!(out.contains("\"rememberClosed\""), "{}", out);
    }
}