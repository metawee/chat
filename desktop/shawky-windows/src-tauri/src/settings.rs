//! The two things each computer chooses: the site to open and the link name (Custom URL Scheme).
//! Kept free of Tauri so it is unit tested with `cargo test`.
use serde::{Deserialize, Serialize};
use std::path::Path;
use url::Url;

const FILE: &str = "settings.json";

const BAD_URL: &str = "الرابط مش مظبوط. اكتبه زي https://chat.example.com";
const NOT_ENCRYPTED: &str = "الرابط لازم يبدأ بـ https علشان المحادثات تفضل مشفرة";
const BAD_SCHEME: &str = "اسم الرابط لازم يبقى حروف إنجليزي وأرقام من غير مسافات، ويبدأ بحرف. زي cwswhatsapp";
const TAKEN_SCHEME: &str = "الاسم ده محجوز لبرنامج تاني أو للنظام. اختار اسم مختلف";

/// Names that belong to the system, the browser or another program we ship.
const RESERVED: [&str; 27] = [
    "http", "https", "ftp", "ftps", "file", "mailto", "tel", "sms", "facetime", "callto", "sip", "sips", "javascript", "data", "blob",
    "about", "chrome", "edge", "ws", "wss", "ssh", "ipc", "asset", "tauri", "whatsapp", "cwscall", "shawkycall",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub url: Url,
    pub scheme: String,
    /// Only ever set by hand in the file.
    pub update_without_asking: bool,
}

/// What is written to the computer. Checked again on every read, like anything typed by hand.
#[derive(Serialize, Deserialize)]
struct Saved {
    url: String,
    scheme: String,
    #[serde(default, rename = "updateWithoutAsking", skip_serializing_if = "std::ops::Not::not")]
    update_without_asking: bool,
}

impl Settings {
    pub fn parse(url: &str, scheme: &str) -> Result<Self, String> {
        Ok(Self { url: clean_url(url)?, scheme: clean_scheme(scheme)?, update_without_asking: false })
    }

    /// Shown the first time. A build for another server can set its own with CWS_APP_URL.
    pub fn suggested() -> Self {
        let url = option_env!("CWS_APP_URL").unwrap_or("https://web.shawkygroup.com");
        Self::parse(url, crate::links::PROTOCOLS[0]).expect("CWS_APP_URL must be an https address")
    }

    pub fn read(dir: &Path) -> Option<Self> {
        let saved: Saved = serde_json::from_slice(&std::fs::read(dir.join(FILE)).ok()?).ok()?;
        let settings = Self::parse(&saved.url, &saved.scheme).ok()?;
        Some(Self { update_without_asking: saved.update_without_asking, ..settings })
    }

    /// Written next to the old file and then renamed, so a power cut never leaves half a file.
    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let saved = Saved { url: self.url.to_string(), scheme: self.scheme.clone(), update_without_asking: self.update_without_asking };
        let next = dir.join("settings.json.new");
        std::fs::write(&next, serde_json::to_vec_pretty(&saved)?)?;
        std::fs::rename(next, dir.join(FILE))
    }
}

fn is_this_computer(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
}

/// Chats and sign-ins never travel in the clear. Plain http is for a server on this same machine only.
fn clean_url(typed: &str) -> Result<Url, String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return Err(BAD_URL.into());
    }
    let mut url = if typed.contains("://") {
        Url::parse(typed).map_err(|_| BAD_URL)?
    } else {
        let secure = Url::parse(&format!("https://{typed}")).map_err(|_| BAD_URL)?;
        if is_this_computer(&secure) { Url::parse(&format!("http://{typed}")).map_err(|_| BAD_URL)? } else { secure }
    };
    let encrypted = url.scheme() == "https" || (url.scheme() == "http" && is_this_computer(&url));
    if !encrypted {
        return Err(if url.scheme() == "http" { NOT_ENCRYPTED } else { BAD_URL }.into());
    }
    if url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(BAD_URL.into());
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// Accepts the name alone or the whole link copied from the CRM settings.
fn clean_scheme(typed: &str) -> Result<String, String> {
    let scheme = typed.trim().split(':').next().unwrap_or_default().to_ascii_lowercase();
    let starts_with_letter = scheme.starts_with(|c: char| c.is_ascii_lowercase());
    let allowed = scheme.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.'));
    if !starts_with_letter || !allowed || !(2..=40).contains(&scheme.len()) {
        return Err(BAD_SCHEME.into());
    }
    if RESERVED.contains(&scheme.as_str()) || scheme.starts_with("ms-") || scheme.starts_with("x-apple") || scheme.starts_with("com.apple") {
        return Err(TAKEN_SCHEME.into());
    }
    Ok(scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(url: &str, scheme: &str) -> (String, String) {
        let settings = Settings::parse(url, scheme).unwrap_or_else(|error| panic!("{url} {scheme}: {error}"));
        (settings.url.to_string(), settings.scheme)
    }

    #[test]
    fn accepts_what_people_type() {
        let expected = ("https://chat.example.com/".to_string(), "mychat".to_string());
        for url in ["https://chat.example.com", " chat.example.com ", "https://chat.example.com/", "HTTPS://Chat.Example.com"] {
            assert_eq!(parsed(url, "mychat"), expected, "{url}");
        }
        for scheme in ["mychat", " MyChat ", "mychat:", "mychat://", "mychat://launch?session={session}"] {
            assert_eq!(parsed("chat.example.com", scheme), expected, "{scheme}");
        }
        assert_eq!(parsed("https://example.com:8443/app/login?x=1#top", "a-b.c+d").0, "https://example.com:8443/app/login");
        assert_eq!(parsed("localhost:3000", "mychat").0, "http://localhost:3000/");
        assert_eq!(parsed("127.0.0.1:3000", "mychat").0, "http://127.0.0.1:3000/");
    }

    #[test]
    fn suggests_settings_that_can_be_saved() {
        let suggested = Settings::suggested();
        assert_eq!(Settings::parse(suggested.url.as_str(), &suggested.scheme), Ok(suggested));
    }

    #[test]
    fn refuses_sites_that_are_not_safe() {
        for url in [
            "",
            "   ",
            "http://chat.example.com",
            "ftp://chat.example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://user:pass@chat.example.com",
            "https://",
            "not a site",
            "localhost.evil.example:80:80",
        ] {
            assert!(Settings::parse(url, "mychat").is_err(), "{url}");
        }
    }

    #[test]
    fn refuses_link_names_that_are_wrong_or_belong_to_others() {
        for scheme in [
            "", "a", "1chat", "my chat", "my_chat", "شات", "my/chat", "http", "HTTPS", "file", "mailto", "tel", "javascript", "data",
            "whatsapp", "cwscall", "shawkycall", "tauri", "ms-settings", "x-apple.systempreferences", &"a".repeat(41),
        ] {
            assert!(Settings::parse("https://chat.example.com", scheme).is_err(), "{scheme}");
        }
    }

    #[test]
    fn stays_on_the_computer_after_saving() {
        let dir = std::env::temp_dir().join(format!("cws-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Settings::read(&dir), None);

        let first = Settings::parse("chat.example.com", "mychat").unwrap();
        first.write(&dir).unwrap();
        assert_eq!(Settings::read(&dir), Some(first));

        let second = Settings::parse("other.example.com", "otherchat").unwrap();
        second.write(&dir).unwrap();
        assert_eq!(Settings::read(&dir), Some(second));

        let quiet = Settings { update_without_asking: true, ..Settings::parse("chat.example.com", "mychat").unwrap() };
        quiet.write(&dir).unwrap();
        assert_eq!(Settings::read(&dir), Some(quiet));

        // A damaged or hand-edited file asks again instead of opening something unexpected.
        let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        for bad in ["", "{", r#"{"url":"http://evil.example","scheme":"mychat"}"#, r#"{"url":"https://chat.example.com"}"#] {
            std::fs::write(&file, bad).unwrap();
            assert_eq!(Settings::read(&dir), None, "{bad}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
