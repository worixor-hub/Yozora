//! Pure address-bar logic (port of Nav.cs, no Windows types).

use std::sync::OnceLock;
use url::Url;

pub const INTERNAL_HOST: &str = "yozora.invalid";
pub const MEDIA_HOST: &str = "media.yozora.invalid";

pub fn engines() -> &'static [(&'static str, &'static str)] {
    &[
        ("ddg", "https://duckduckgo.com/?q="),
        ("google", "https://www.google.com/search?q="),
        ("bing", "https://www.bing.com/search?q="),
        ("startpage", "https://www.startpage.com/do/search?q="),
    ]
}

fn bangs() -> &'static [(&'static str, &'static str)] {
    &[
        ("!ddg", "https://duckduckgo.com/?q="),
        ("!g", "https://www.google.com/search?q="),
        ("!yt", "https://www.youtube.com/results?search_query="),
        ("!w", "https://en.wikipedia.org/wiki/Special:Search?search="),
    ]
}

fn scheme_blacklist() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::RegexBuilder::new(r"^(javascript|data|vbscript|about|edge|chrome):")
            .case_insensitive(true)
            .build()
            .unwrap()
    })
}

fn http_prefix() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::RegexBuilder::new(r"^https?://")
            .case_insensitive(true)
            .build()
            .unwrap()
    })
}

fn host_pattern() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::RegexBuilder::new(
            r"^(localhost|\d{1,3}(\.\d{1,3}){3}|([\p{L}\p{N}-]+\.)+(\p{L}{2,}|xn--[a-z0-9-]+))(:\d{1,5})?([/?#].*)?$",
        )
        .case_insensitive(true)
        .build()
        .unwrap()
    })
}

/// Percent-encode like JavaScript's encodeURIComponent / .NET Uri.EscapeDataString.
pub fn escape_data(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(b as char),
            _ => {
                // Non-ASCII bytes come from the UTF-8 encoding of the character.
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

/// Returns an http(s) URL for the typed text, or None if it must not be opened.
pub fn resolve(input: &str, engine: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.chars().count() > 8000 {
        return None;
    }

    // Bang prefixes: "!yt lofi" etc.
    if let Some(space) = s.find(' ') {
        let head = s[..space].to_lowercase();
        if let Some((_, prefix)) = bangs().iter().find(|(b, _)| *b == head) {
            return Some(format!("{}{}", prefix, escape_data(s[space + 1..].trim())));
        }
    }

    // Local files (Brave-style): a Windows path or file:// URL opens as a
    // file link instead of being searched.
    if let Some(u) = local_file_url(s) {
        return allowed(&u).then(|| absolute(&u));
    }

    if scheme_blacklist().is_match(s) {
        return None;
    }

    if http_prefix().is_match(s) {
        return allowed(s).then(|| absolute(s));
    }

    let looks_like_host = s.find(' ').is_none() && host_pattern().is_match(s);
    if looks_like_host {
        let local = s.to_lowercase().starts_with("localhost") || s.starts_with("127.");
        let url = format!("{}{}", if local { "http://" } else { "https://" }, s);
        return allowed(&url).then(|| absolute(&url));
    }

    let prefix = engines()
        .iter()
        .find(|(k, _)| *k == engine)
        .map(|(_, v)| *v)
        .unwrap_or("https://duckduckgo.com/?q=");
    Some(format!("{}{}", prefix, escape_data(s)))
}

/// Convert a Windows path (`C:\\x.png`, `C:/x.png`, UNC) or an existing
/// `file://` URL into a normalized `file:///` URL. Returns None for anything
/// that is not a local file reference.
fn local_file_url(s: &str) -> Option<String> {
    if s.len() >= 7 && s[..7].eq_ignore_ascii_case("file://") {
        let u = Url::parse(s).ok()?;
        if u.scheme() != "file" {
            return None;
        }
        // file://C:/x (drive as host) -> file:///C:/x
        if let Some(host) = u.host_str() {
            if host.len() == 1 && host.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && u.path().starts_with('/') {
                return Some(format!("file:///{}{}", host.to_uppercase(), u.path()));
            }
        }
        if !u.path().starts_with('/') {
            return None;
        }
        return Some(u.as_str().to_string());
    }
    let is_drive = s.len() >= 3 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' && (s.as_bytes()[2] == b'\\' || s.as_bytes()[2] == b'/');
    if !is_drive && !s.starts_with("\\\\") {
        return None;
    }
    let mut out = String::from("file:///");
    for ch in s.chars() {
        match ch {
            '\\' => out.push('/'),
            c if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | ':' | '/') => out.push(c),
            c => {
                let mut buf = [0; 4];
                for b in c.encode_utf8(&mut buf).as_bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
        }
    }
    Some(out)
}

fn absolute(url: &str) -> String {
    // Normalize like Uri.AbsoluteUri (keeps trailing slash on bare hosts).
    Url::parse(url).map(|u| u.as_str().to_string()).unwrap_or_else(|_| url.to_string())
}

/// What a website tab is allowed to load as a top-level page.
pub fn allowed(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    if u.scheme() == "file" {
        // Local file links only: absolute path, no internal hosts.
        let host = u.host_str().unwrap_or("").to_lowercase();
        return u.path().starts_with('/') && host != INTERNAL_HOST && !host.ends_with(&format!(".{}", INTERNAL_HOST));
    }
    if u.scheme() != "http" && u.scheme() != "https" {
        return false;
    }
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    let host = u.host_str().unwrap_or("").trim_end_matches('.').to_lowercase();
    host != INTERNAL_HOST && !host.ends_with(&format!(".{}", INTERNAL_HOST))
}

/// C# Nav.cs IsPlainHttp: scheme http && !u.IsLoopback — loopback covers every
/// 127.x address, ::1 and *.localhost (url crate lowercases the host).
pub fn is_plain_http(url: &str) -> bool {
    match Url::parse(url) {
        Ok(u) => u.scheme() == "http" && !is_loopback_host(&u),
        Err(_) => false,
    }
}

fn is_loopback_host(u: &Url) -> bool {
    let host = u.host_str().unwrap_or("");
    if host.ends_with(".localhost") || host == "localhost" {
        return true;
    }
    match u.host() {
        // Url::Host::Ipv4 covers 127.x; Ipv6 the ::1 form.
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    }
}

pub fn to_https(url: &str) -> String {
    let Ok(mut u) = Url::parse(url) else { return url.to_string() };
    // Drop an explicit :80 port, switch scheme.
    if u.port_or_known_default() == Some(80) && u.port() == Some(80) {
        let _ = u.set_port(None);
    }
    let _ = u.set_scheme("https");
    u.as_str().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_basics() {
        assert_eq!(resolve("example.com", "ddg").unwrap(), "https://example.com/");
        assert_eq!(resolve("localhost:3000", "ddg").unwrap(), "http://localhost:3000/");
        assert_eq!(
            resolve("hello world", "ddg").unwrap(),
            "https://duckduckgo.com/?q=hello%20world"
        );
        assert_eq!(
            resolve("!yt lofi", "ddg").unwrap(),
            "https://www.youtube.com/results?search_query=lofi"
        );
    }

    #[test]
    fn resolve_blocked() {
        for bad in [
            "javascript:alert(1)",
            "data:text/html,x",
            "https://user:pw@example.com",
            "https://yozora.invalid/app.html",
            "https://media.yozora.invalid/a.png",
            "https://YOZORA.invalid./",
            "",
        ] {
            assert_eq!(resolve(bad, "ddg"), None, "blocked {:?}", bad);
        }
    }

    #[test]
    fn local_files() {
        assert_eq!(resolve("C:\\Users\\me\\pic.png", "ddg").unwrap(), "file:///C:/Users/me/pic.png");
        assert_eq!(resolve("C:/Users/me/my pic.png", "ddg").unwrap(), "file:///C:/Users/me/my%20pic.png");
        assert_eq!(resolve("file:///C:/x.png", "ddg").unwrap(), "file:///C:/x.png");
        assert_eq!(resolve("file://C:/x.png", "ddg").unwrap(), "file:///C:/x.png");
        assert!(allowed("file:///C:/x.png"));
        assert!(!allowed("file://yozora.invalid/x.png"));
    }

    #[test]
    fn allowed_and_upgrade() {
        assert!(!allowed("ms-settings:foo"));
        assert!(is_plain_http("http://example.com"));
        assert!(!is_plain_http("http://127.0.0.1:8000"));
        // C# Uri.IsLoopback covers the whole 127/8 range, ::1 and *.localhost.
        assert!(!is_plain_http("http://127.0.0.2/"));
        assert!(!is_plain_http("http://[::1]:3000/"));
        assert!(!is_plain_http("http://foo.localhost/"));
        assert_eq!(to_https("http://example.com/a?b=1"), "https://example.com/a?b=1");
    }

    #[test]
    fn engines_and_bangs() {
        assert!(resolve("test", "google").unwrap().starts_with("https://www.google.com/search?q="));
        assert!(resolve("!w Rust", "ddg").unwrap().contains("wikipedia.org"));
        assert_eq!(escape_data("a b&c=d"), "a%20b%26c%3Dd");
    }
}