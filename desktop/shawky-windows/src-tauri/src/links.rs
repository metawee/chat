//! Deep-link and navigation rules, kept free of Tauri so they are unit tested with `cargo test`.
use crate::settings::Settings;
use url::Url;

/// Always ours, whatever name is chosen in the settings: cwswhatsapp:// is the usual link and
/// shawkywhatsapp:// keeps older CRM buttons working.
pub const PROTOCOLS: [&str; 2] = ["cwswhatsapp", "shawkywhatsapp"];

/// Same format the server accepts (Shawky::LaunchesController::SESSION_FORMAT).
fn valid_session(session: &str) -> bool {
    session.len() >= 10
        && session.len() <= 130
        && session.starts_with("s_")
        && session[2..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// cwswhatsapp://launch?session=s_xxx -> https://chat.example.com/shawky/launch?session=s_xxx.
/// Anything else (other host, bad session) is ignored.
pub fn launch_url_from(deep_link: &str, settings: &Settings) -> Option<Url> {
    let link = Url::parse(deep_link).ok()?;
    let ours = PROTOCOLS.contains(&link.scheme()) || link.scheme() == settings.scheme;
    if !ours || link.host_str() != Some("launch") {
        return None;
    }
    let session = link.query_pairs().find(|(key, _)| key == "session")?.1.into_owned();
    if !valid_session(&session) {
        return None;
    }
    let mut target = settings.url.join("/shawky/launch").ok()?;
    target.query_pairs_mut().append_pair("session", &session);
    Some(target)
}

/// On Windows the deep link arrives as a command-line argument (macOS sends an event instead).
pub fn deep_link_from_args<'a>(args: &'a [String], scheme: &str) -> Option<&'a str> {
    let ours = |arg: &str| PROTOCOLS.iter().copied().chain([scheme]).any(|name| arg.starts_with(&format!("{name}://")));
    args.iter().map(String::as_str).find(|arg| ours(arg))
}

pub fn is_app_url(candidate: &Url, app_url: &Url) -> bool {
    candidate.origin() == app_url.origin()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings::parse("https://chat.example.com/app/login", "mychat").unwrap()
    }

    #[test]
    fn turns_the_crm_deep_link_into_the_launch_url() {
        // The chosen name works, and so do the two built-in ones, so no CRM button stops working.
        for scheme in ["mychat", "cwswhatsapp", "shawkywhatsapp"] {
            let url = launch_url_from(&format!("{scheme}://launch?session=s_arZUC0VOUpqBfwQqO8ymgPZm"), &settings()).unwrap();
            assert_eq!(url.as_str(), "https://chat.example.com/shawky/launch?session=s_arZUC0VOUpqBfwQqO8ymgPZm");
        }
    }

    #[test]
    fn ignores_other_hosts_bad_sessions_and_schemes() {
        for link in [
            "mychat://other?session=s_arZUC0VOUpqBfwQqO8ymgPZm",
            "mychat://launch?session=../../etc",
            "mychat://launch?session=s_short",
            "mychat://launch",
            "otherchat://launch?session=s_arZUC0VOUpqBfwQqO8ymgPZm",
            "https://evil.example/launch?session=s_arZUC0VOUpqBfwQqO8ymgPZm",
            "not a url",
        ] {
            assert_eq!(launch_url_from(link, &settings()), None, "{link}");
        }
    }

    #[test]
    fn finds_the_deep_link_among_arguments() {
        let args = |link: &str| vec!["C:\\CWS WhatsApp.exe".to_string(), link.to_string()];
        for link in ["mychat://launch?session=s_abcdefgh12", "cwswhatsapp://launch?session=s_abcdefgh12"] {
            assert_eq!(deep_link_from_args(&args(link), "mychat"), Some(link));
        }
        assert_eq!(deep_link_from_args(&args("mychat://launch?session=s_abcdefgh12"), "otherchat"), None);
        assert_eq!(deep_link_from_args(&["app.exe".to_string()], "mychat"), None);
    }

    #[test]
    fn keeps_navigation_inside_the_chosen_site() {
        let app = settings().url;
        assert!(is_app_url(&Url::parse("https://chat.example.com/app/accounts/1/conversations/2").unwrap(), &app));
        assert!(!is_app_url(&Url::parse("http://chat.example.com/app").unwrap(), &app));
        assert!(!is_app_url(&Url::parse("https://chat.example.com.evil.example/").unwrap(), &app));
        assert!(!is_app_url(&Url::parse("https://system.example.com/").unwrap(), &app));
    }
}
