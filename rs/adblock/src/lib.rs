//! Ad and tracker blocking with Adblock Plus style filter lists (the common subset).
//! Port of Blocker.cs.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{LazyLock, OnceLock};

// ---------- resource kinds (bitmask) ----------

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Kind(u32);

impl Kind {
    pub const SCRIPT: Kind = Kind(1);
    pub const IMAGE: Kind = Kind(2);
    pub const STYLE: Kind = Kind(4);
    pub const XHR: Kind = Kind(8);
    pub const FRAME: Kind = Kind(16);
    pub const FONT: Kind = Kind(32);
    pub const MEDIA: Kind = Kind(64);
    pub const SOCKET: Kind = Kind(128);
    pub const PING: Kind = Kind(256);
    pub const OTHER: Kind = Kind(512);
    pub const ALL: Kind = Kind(1023);

    pub const fn contains(self, other: Kind) -> bool { self.0 & other.0 != 0 }
}

impl std::ops::BitAnd for Kind {
    type Output = Kind;
    fn bitand(self, rhs: Kind) -> Kind { Kind(self.0 & rhs.0) }
}
impl std::ops::Not for Kind {
    type Output = Kind;
    fn not(self) -> Kind { Kind(!self.0 & Kind::ALL.0) }
}

fn kind_of(name: &str) -> Option<Kind> {
    Some(match name {
        "script" => Kind::SCRIPT,
        "image" => Kind::IMAGE,
        "stylesheet" => Kind::STYLE,
        "xmlhttprequest" | "fetch" => Kind::XHR,
        "subdocument" => Kind::FRAME,
        "font" => Kind::FONT,
        "media" => Kind::MEDIA,
        "websocket" => Kind::SOCKET,
        "ping" => Kind::PING,
        "object" | "other" => Kind::OTHER,
        _ => return None,
    })
}

// ---------- rules ----------

struct Rule {
    pattern: Option<String>,
    kinds: Kind,
    party: i8, // 0 any, 1 third-party only, -1 first-party only
    on: Option<Vec<String>>,
    not_on: Option<Vec<String>>,
    regex: OnceLock<regex::Regex>,
}

impl Rule {
    fn new() -> Self {
        Self { pattern: None, kinds: Kind::ALL, party: 0, on: None, not_on: None, regex: OnceLock::new() }
    }

    fn matches(&self, url: &str, page_host: &str, third: bool, kind: Kind) -> bool {
        if !self.kinds.contains(kind) { return false; }
        if self.party == 1 && !third { return false; }
        if self.party == -1 && third { return false; }
        if let Some(on) = &self.on {
            if !host_in(page_host, on.iter()) { return false; }
        }
        if let Some(not_on) = &self.not_on {
            if host_in(page_host, not_on.iter()) { return false; }
        }
        let Some(pattern) = &self.pattern else { return true }; // plain ||domain^ rule, matched by host already
        self.regex
            .get_or_init(|| {
                regex::RegexBuilder::new(&to_regex(pattern)).build()
                    .unwrap_or_else(|_| regex::Regex::new("(?!)").unwrap())
            })
            .is_match(url)
    }
}

// ---------- index ----------

struct Index {
    hosts: HashMap<String, Vec<Rule>>,
    tokens: HashMap<String, Vec<Rule>>,
    rest: Vec<Rule>,
}

static HOST_RULE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^\|\|([a-z0-9.-]+)\^$").unwrap());
static TOKEN_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"[a-z0-9%]{3,}").unwrap());

impl Index {
    fn new() -> Self {
        Self { hosts: HashMap::new(), tokens: HashMap::new(), rest: Vec::new() }
    }

    fn add(&mut self, pattern: &str, mut rule: Rule) {
        if let Some(caps) = HOST_RULE.captures(pattern) {
            self.hosts.entry(caps[1].to_string()).or_default().push(rule);
            return;
        }
        rule.pattern = Some(pattern.to_string());
        let bytes = pattern.as_bytes();
        let mut best = String::new();
        for t in TOKEN_RE.find_iter(pattern) {
            // Only tokens that must appear whole in the URL may be used as index keys.
            let left = t.start() > 0 && bytes[t.start() - 1] != b'*';
            let right = t.end() < pattern.len() && bytes[t.end()] != b'*';
            if left && right && t.len() > best.len()
                && t.as_str() != "http" && t.as_str() != "https" && t.as_str() != "www"
            {
                best = t.as_str().to_string();
            }
        }
        if !best.is_empty() {
            self.tokens.entry(best).or_default().push(rule);
        } else {
            self.rest.push(rule);
        }
    }

    fn any(&self, url: &str, host: &str, tokens: &[String], page_host: &str, third: bool, kind: Kind) -> bool {
        let mut h = host;
        loop {
            if let Some(list) = self.hosts.get(h) {
                for r in list {
                    if r.matches(url, page_host, third, kind) { return true; }
                }
            }
            match parent(h) {
                Some(p) => h = p,
                None => break,
            }
        }
        for t in tokens {
            if let Some(list) = self.tokens.get(t) {
                for r in list {
                    if r.matches(url, page_host, third, kind) { return true; }
                }
            }
        }
        for r in &self.rest {
            if r.matches(url, page_host, third, kind) { return true; }
        }
        false
    }

    /// Whole-host rules only (`||ads.example^`), used for page navigations.
    fn host_hit(&self, url: &str, host: &str, page_host: &str, third: bool, kind: Kind) -> bool {
        let mut h = host;
        loop {
            if let Some(list) = self.hosts.get(h) {
                if list.iter().any(|r| r.matches(url, page_host, third, kind)) { return true; }
            }
            match parent(h) {
                Some(p) => h = p,
                None => return false,
            }
        }
    }
}

// ---------- blocker ----------

static OPTIONS_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^~?[a-z0-9_-]+(=[^,]*)?(,~?[a-z0-9_-]+(=[^,]*)?)*$").unwrap()
});
static DOC_HOST_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^\|\|([a-z0-9.-]+)\^?").unwrap());

/// Result of parsing the `$...` options of a rule.
enum Parsed {
    /// Continue with `line` truncated at the '$'; these are the parsed extras.
    Rule { kinds: Kind, party: i8, on: Option<Vec<String>>, not_on: Option<Vec<String>> },
    /// @@||host^$document / $elemhide — consumed entirely. Bool: document (page allow) vs elemhide.
    Page(String, bool),
    /// Unsupported option or raw-regex rule: skip the whole line.
    Skip,
}

pub struct Blocker {
    block: Index,
    allow: Index,
    generic: Vec<String>,
    specific: HashMap<String, Vec<String>>,
    unhide: HashMap<String, HashSet<String>>,
    page_allow: Vec<String>,
    no_hide: Vec<String>,
    pub rules: usize,
}

impl Default for Blocker {
    fn default() -> Self { Self::new() }
}

impl Blocker {
    pub fn new() -> Self {
        Self {
            block: Index::new(),
            allow: Index::new(),
            generic: Vec::new(),
            specific: HashMap::new(),
            unhide: HashMap::new(),
            page_allow: Vec::new(),
            no_hide: Vec::new(),
            rules: 0,
        }
    }

    pub fn load<I, P>(files: I) -> std::io::Result<Self>
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        let mut b = Self::new();
        for f in files {
            let path = f.as_ref();
            if !path.exists() { continue; }
            let text = fs::read_to_string(path)?;
            for line in text.lines() {
                b.add(line);
            }
        }
        Ok(b)
    }

    pub fn add(&mut self, raw: &str) {
        let mut line: &str = raw.trim();
        if line.len() < 3 || line.starts_with('!') || line.starts_with('[') { return; }
        if line.contains("#?#") || line.contains("#$#") { return; }

        // Cosmetic filters.
        let hide = line.find("##");
        let show = line.find("#@#");
        if hide.is_some() || show.is_some() {
            let (at, exception) = match show {
                Some(s) => (s, true),
                None => (hide.unwrap(), false),
            };
            self.cosmetic(line, at, exception);
            return;
        }

        let mut exception = false;
        if let Some(rest) = line.strip_prefix("@@") {
            exception = true;
            line = rest;
        }

        // Options after the last '$'.
        let mut kinds = Kind::ALL;
        let mut party: i8 = 0;
        let mut on: Option<Vec<String>> = None;
        let mut not_on: Option<Vec<String>> = None;
        if let Some(dollar) = line.rfind('$') {
            let opts = &line[dollar + 1..];
            if OPTIONS_RE.is_match(opts) {
                match self.parse_options(opts, exception, &line[..dollar]) {
                    Parsed::Skip => return,
                    Parsed::Page(host, is_doc) => {
                        if is_doc { self.page_allow.push(host); } else { self.no_hide.push(host); }
                        return;
                    }
                    Parsed::Rule { kinds: k, party: p, on: o, not_on: n } => {
                        kinds = k; party = p; on = o; not_on = n;
                    }
                }
                line = &line[..dollar];
            }
        }

        if line.len() < 3 || (line.starts_with('/') && line.ends_with('/')) { return; } // raw regex rules skipped
        let mut rule = Rule::new();
        rule.kinds = kinds;
        rule.party = party;
        rule.on = on;
        rule.not_on = not_on;
        let lower = line.to_lowercase();
        if exception { self.allow.add(&lower, rule); } else { self.block.add(&lower, rule); }
        self.rules += 1;
    }

    fn parse_options(&self, opts: &str, exception: bool, pattern: &str) -> Parsed {
        let mut wanted = Kind(0);
        let mut unwanted = Kind(0);
        let mut party: i8 = 0;
        let mut on: Option<Vec<String>> = None;
        let mut not_on: Option<Vec<String>> = None;
        for o in opts.split(',') {
            let not = o.starts_with('~');
            let name = if not { &o[1..] } else { o };
            if let Some(k) = kind_of(name) {
                if not { unwanted = Kind(unwanted.0 | k.0); } else { wanted = Kind(wanted.0 | k.0); }
            } else if name == "third-party" {
                party = if not { -1 } else { 1 };
            } else if let Some(domains) = name.strip_prefix("domain=") {
                let (a, n) = split_domains(domains.split('|'));
                on = a;
                not_on = n;
            } else if exception && (name == "document" || name == "elemhide") {
                if let Some(caps) = DOC_HOST_RE.captures(pattern) {
                    return Parsed::Page(caps[1].to_string(), name == "document");
                }
                return Parsed::Skip;
            } else if name != "match-case" {
                return Parsed::Skip; // unsupported option: skip the whole rule
            }
        }
        let base = if wanted.0 != 0 { wanted } else { Kind::ALL };
        Parsed::Rule { kinds: base & !unwanted, party, on, not_on }
    }

    fn cosmetic(&mut self, line: &str, at: usize, exception: bool) {
        let selector = &line[at + if exception { 3 } else { 2 }..];
        if selector.is_empty() || selector.contains('{') || selector.contains('}')
            || selector.starts_with("+js") || selector.contains(":-abp-") || selector.contains(":has-text")
        {
            return;
        }
        let domains = &line[..at];
        if domains.is_empty() {
            if !exception { self.generic.push(selector.to_string()); self.rules += 1; }
            return;
        }
        for d in domains.split(',') {
            if d.starts_with('~') { continue; }
            if exception {
                self.unhide.entry(d.to_string()).or_default().insert(selector.to_string());
            } else {
                self.specific.entry(d.to_string()).or_default().push(selector.to_string());
                self.rules += 1;
            }
        }
    }

    pub fn should_block(&self, url: &str, page_host: &str, kind: Kind) -> bool {
        let lower = url.to_lowercase();
        self.should_block_lower(&lower, page_host, kind)
    }

    /// Same as `should_block` but takes the already-lowercased URL (the guard in
    /// tabs.rs logs and compares lowercase URLs anyway).
    pub fn should_block_lower(&self, lower_url: &str, page_host: &str, kind: Kind) -> bool {
        let Ok(u) = url::Url::parse(lower_url) else { return false };
        if u.scheme() != "http" && u.scheme() != "https" && u.scheme() != "ws" && u.scheme() != "wss" {
            return false;
        }
        let host = u.host_str().unwrap_or("").to_lowercase();
        let page_host = page_host.to_lowercase();
        if host_in(&page_host, self.page_allow.iter()) { return false; }
        let third = !page_host.is_empty() && site(&host) != site(&page_host);
        let mut tokens = Vec::new();
        for m in TOKEN_RE.find_iter(lower_url) {
            tokens.push(m.as_str().to_string());
        }
        self.block.any(lower_url, &host, &tokens, &page_host, third, kind)
            && !self.allow.any(lower_url, &host, &tokens, &page_host, third, kind)
    }

    /// Should a page navigation from `from_host` to `url` be cancelled (ad redirect)?
    /// Deliberately narrow: only whole-host rules, only to another site, never when
    /// there is no previous page. Path and pattern rules never cancel a page.
    pub fn should_block_navigation(&self, url: &str, from_host: &str) -> bool {
        if from_host.is_empty() { return false; }
        let lower = url.to_lowercase();
        let Ok(u) = url::Url::parse(&lower) else { return false };
        if u.scheme() != "http" && u.scheme() != "https" { return false; }
        let host = u.host_str().unwrap_or("");
        let from = from_host.to_lowercase();
        if site(host) == site(&from) || host_in(&from, self.page_allow.iter()) { return false; }
        if !self.block.host_hit(&lower, host, &from, true, Kind::FRAME) { return false; }
        let tokens: Vec<String> = TOKEN_RE.find_iter(&lower).map(|m| m.as_str().to_string()).collect();
        !self.allow.any(&lower, host, &tokens, &from, true, Kind::FRAME)
    }

    /// CSS that hides ad boxes on a page. One rule per selector, so a bad one only breaks itself.
    pub fn css(&self, host: &str) -> String {
        let host = host.to_lowercase();
        if host_in(&host, self.page_allow.iter()) || host_in(&host, self.no_hide.iter()) {
            return String::new();
        }
        let mut off: HashSet<&String> = HashSet::new();
        let mut mine: Vec<&String> = Vec::new();
        let mut h = host.as_str();
        loop {
            if let Some(set) = self.unhide.get(h) {
                for s in set { off.insert(s); }
            }
            if let Some(list) = self.specific.get(h) {
                for s in list { mine.push(s); }
            }
            match parent(h) {
                Some(p) => h = p, // Note: borrows from `host` via slices; safe because parents are substrings.
                None => break,
            }
        }
        let mut out = String::new();
        for group in [self.generic.iter().collect::<Vec<_>>(), mine] {
            for s in group {
                if !off.contains(s) {
                    out.push_str(s);
                    out.push_str("{display:none!important}\n");
                }
            }
        }
        out
    }
}

// ---------- helpers ----------

fn split_domains<'a, I: Iterator<Item = &'a str>>(all: I) -> (Option<Vec<String>>, Option<Vec<String>>) {
    let mut a = Vec::new();
    let mut n = Vec::new();
    for d in all {
        if let Some(rest) = d.strip_prefix('~') { n.push(rest.to_string()); } else { a.push(d.to_string()); }
    }
    (if a.is_empty() { None } else { Some(a) }, if n.is_empty() { None } else { Some(n) })
}

/// ABP pattern -> regex source. Mirrors Blocker.ToRegex in the C# build.
fn to_regex(p: &str) -> String {
    let mut sb = String::new();
    let bytes = p.as_bytes();
    let mut start = 0usize;
    let mut end = p.len();
    if p.starts_with("||") {
        sb.push_str("^[a-z-]+://([^/?#]*\\.)?");
        start = 2;
    } else if p.starts_with('|') {
        sb.push('^');
        start = 1;
    }
    let anchor_end = end > start && bytes[end - 1] == b'|';
    if anchor_end { end -= 1; }
    for ch in p[start..end].chars() {
        match ch {
            '*' => sb.push_str(".*"),
            '^' => sb.push_str("([^a-z0-9_.%-]|$)"),
            c => {
                if c.is_alphanumeric() || c == '_' { sb.push(c); } else { sb.push('\\'); sb.push(c); }
            }
        }
    }
    if anchor_end { sb.push('$'); }
    sb
}

/// "a.b.example.co.uk" -> "example.co.uk". A heuristic, not the full public suffix list.
pub fn site(host: &str) -> String {
    let p: Vec<&str> = host.split('.').collect();
    if p.len() <= 2 { return host.to_string(); }
    let n = if p[p.len() - 1].len() == 2 && p[p.len() - 2].len() <= 3 { 3 } else { 2 };
    p[p.len() - n..].join(".")
}

fn parent(host: &str) -> Option<&str> {
    host.find('.').map(|i| &host[i + 1..])
}

fn host_in<'a, I>(host: &str, domains: I) -> bool
where
    I: Iterator<Item = &'a String>,
{
    for d in domains {
        if host == d || host.ends_with(&format!(".{}", d)) { return true; }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocker() -> Blocker {
        let mut b = Blocker::new();
        for l in [
            "||ads.example^",
            "/banner/*/ad.",
            "||track.example^$third-party",
            "||cdn.example^$script,domain=news.example|~sport.news.example",
            "@@||ads.example/allowed^",
            "@@||friendly.example^$document",
            "##.ad-box",
            "site.example##.promo",
            "site.example#@#.ad-box",
        ] {
            b.add(l);
        }
        b
    }

    #[test]
    fn network_rules() {
        let b = blocker();
        let hit = |url: &str, page: &str, kind: Kind| b.should_block(url, page, kind);
        assert!(hit("https://ads.example/x.js", "page.example", Kind::SCRIPT), "host rule");
        assert!(hit("https://sub.ads.example/x.js", "page.example", Kind::SCRIPT), "subdomain");
        assert!(!hit("https://notads.example/x.js", "page.example", Kind::SCRIPT), "similar host");
        assert!(!hit("https://ads.example/allowed/x.js", "page.example", Kind::SCRIPT), "exception");
        assert!(hit("https://x.example/banner/1/ad.png", "page.example", Kind::IMAGE), "path rule");
        assert!(hit("https://track.example/p", "page.example", Kind::PING), "third party");
        assert!(!hit("https://track.example/p", "track.example", Kind::PING), "first party");
        assert!(hit("https://cdn.example/a.js", "news.example", Kind::SCRIPT), "domain option");
        assert!(!hit("https://cdn.example/a.js", "sport.news.example", Kind::SCRIPT), "excluded domain");
        assert!(!hit("https://cdn.example/a.png", "news.example", Kind::IMAGE), "type option");
        assert!(!hit("https://ads.example/x.js", "friendly.example", Kind::SCRIPT), "page allowlist");
    }

    #[test]
    fn cosmetic_rules() {
        let b = blocker();
        assert!(b.css("other.example").contains(".ad-box"), "generic cosmetic");
        assert!(b.css("site.example").contains(".promo"), "site cosmetic");
        assert!(!b.css("site.example").contains(".ad-box"), "cosmetic exception");
    }

    #[test]
    fn site_heuristic() {
        assert_eq!(site("a.b.example.co.uk"), "example.co.uk");
        assert_eq!(site("news.ycombinator.com"), "ycombinator.com");
        assert_eq!(site("localhost"), "localhost");
    }

    #[test]
    fn real_lists() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../source/filters");
        let files = ["easylist.txt", "easyprivacy.txt", "easylist-germany.txt"]
            .iter()
            .map(|f| format!("{}/{}", dir, f));
        let b = Blocker::load(files).unwrap();
        println!("real lists: {} rules", b.rules);
        assert!(b.rules > 50_000, "real lists load");
        assert!(b.should_block("https://securepubads.g.doubleclick.net/tag/js/gpt.js", "example.org", Kind::SCRIPT), "doubleclick");
        assert!(b.should_block("https://www.google-analytics.com/analytics.js", "example.org", Kind::SCRIPT), "analytics");
        for ok in [
            "https://en.wikipedia.org/static/images/logo.png",
            "https://news.ycombinator.com/news.css",
            "https://www.youtube.com/s/player/abc/base.js",
        ] {
            let host = url::Url::parse(ok).unwrap().host_str().unwrap().to_string();
            assert!(!b.should_block(ok, &host, Kind::SCRIPT), "not blocked: {}", ok);
        }
    }

    // ---- page navigation check ----

    #[test]
    fn navigation_blocks_ad_hosts_only_across_sites() {
        let b = blocker();
        assert!(b.should_block_navigation("https://ads.example/landing", "news.example"), "ad redirect");
        assert!(b.should_block_navigation("https://sub.ads.example/", "news.example"), "subdomain");
        assert!(!b.should_block_navigation("https://ads.example/", ""), "no previous page");
        assert!(!b.should_block_navigation("https://ads.example/b", "ads.example"), "same site");
        assert!(!b.should_block_navigation("https://ads.example/allowed/x", "news.example"), "exception");
        assert!(!b.should_block_navigation("https://ads.example/", "friendly.example"), "page allowlist");
        assert!(!b.should_block_navigation("https://cdn.example/", "news.example"), "script-only rule");
    }

    #[test]
    fn navigation_ignores_pattern_rules() {
        let mut b = Blocker::new();
        b.add("_ad^");
        b.add("/banner/*/ad.");
        assert!(!b.should_block_navigation("https://github.com/trending", "news.example"));
        assert!(!b.should_block_navigation("https://x.example/banner/1/ad.html", "news.example"));
    }

    #[test]
    fn navigation_real_lists() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../source/filters");
        let files = ["easylist.txt", "easyprivacy.txt", "easylist-germany.txt"]
            .iter()
            .map(|f| format!("{}/{}", dir, f));
        let b = Blocker::load(files).unwrap();
        for url in [
            "https://www.google.com/",
            "https://github.com/trending",
            "https://news.ycombinator.com/",
            "https://en.wikipedia.org/wiki/Main_Page",
            "https://www.reddit.com/r/rust/new/",
            "https://www.youtube.com/watch?v=abc",
            "https://accounts.google.com/signin",
        ] {
            assert!(!b.should_block_navigation(url, "example.org"), "normal link blocked: {}", url);
        }
        assert!(b.should_block_navigation("https://ad.doubleclick.net/x", "example.org"), "ad host");
    }
}
