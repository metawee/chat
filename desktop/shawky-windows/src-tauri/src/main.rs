// CWS WhatsApp for Windows and macOS: a window on the site chosen in the settings that also handles
// the CRM's cwswhatsapp://launch?session=... links. The site runs as in a browser, with only its own
// origin allowed inside the window and no way to talk to the app. Only the local settings page can.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod link_name;
mod links;
mod settings;
mod updates;

use serde::Serialize;
use settings::Settings;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
#[cfg(target_os = "macos")]
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_opener::OpenerExt;

const MAIN: &str = "main";
const SETTINGS: &str = "settings";

#[derive(Default)]
struct Shared {
    /// None until the first save on this computer.
    settings: Mutex<Option<Settings>>,
    /// A CRM link that arrived before the settings were saved; opened right after.
    waiting: Mutex<Option<String>>,
}

impl Shared {
    fn settings(&self) -> Option<Settings> {
        self.settings.lock().unwrap().clone()
    }
}

fn main() {
    tauri::Builder::default()
        // Must be first: a second launch (CRM button while the app is open) hands its link to this one.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| open_link(app, link_in(app, &args))))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Shared::default())
        .manage(updates::Updates::default())
        .invoke_handler(tauri::generate_handler![load_settings, save_settings, updates::update_state, updates::update_answer])
        .setup(|app| {
            let handle = app.handle().clone();
            let saved = app.path().app_config_dir().ok().and_then(|dir| Settings::read(&dir));
            *app.state::<Shared>().settings.lock().unwrap() = saved.clone();
            build_tray(&handle)?;
            #[cfg(target_os = "macos")]
            build_menu(&handle)?;

            let args: Vec<String> = std::env::args().collect();
            let link = link_in(&handle, &args);
            // macOS hands links over as an event, before or after this point, never as arguments.
            #[cfg(target_os = "macos")]
            let link = {
                let events = handle.clone();
                app.deep_link().on_open_url(move |event| {
                    open_link(&events, event.urls().first().map(Url::to_string));
                });
                app.deep_link().get_current().ok().flatten().and_then(|urls| urls.first().map(Url::to_string)).or(link)
            };
            open_link(&handle, link);
            updates::start(&handle);

            // Repairs the link name if the program was moved or something else removed it.
            if let Some(saved) = saved {
                std::thread::spawn(move || link_name::claim(&handle, &saved.scheme, None));
            }
            Ok(())
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => open_link(app, None),
            "settings" => show_settings(app),
            "update" => updates::check(app, true),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else { return };
            if window.label() == MAIN {
                // Closing hides to the tray so new-message notifications keep arriving.
                api.prevent_close();
                let _ = window.hide();
            } else if window.label() == SETTINGS && window.state::<Shared>().settings().is_none() {
                window.app_handle().exit(0);
            }
        })
        .build(tauri::generate_context!())
        .expect("error while starting CWS WhatsApp")
        .run(|_app, _event| {
            // Clicking the Dock icon brings back a window that was closed to the menu bar.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { has_visible_windows: false, .. } = _event {
                open_link(_app, None);
            }
        });
}

#[derive(Serialize)]
struct Form {
    url: String,
    scheme: String,
    first: bool,
    version: String,
}

#[tauri::command]
fn load_settings(app: AppHandle, window: WebviewWindow, shared: State<'_, Shared>) -> Result<Form, String> {
    from_settings_window(&window)?;
    let saved = shared.settings();
    let first = saved.is_none();
    let shown = saved.unwrap_or_else(Settings::suggested);
    Ok(Form { url: shown.url.to_string(), scheme: shown.scheme, first, version: app.package_info().version.to_string() })
}

// Async because Windows cannot create a window from a command that holds the main thread.
#[tauri::command]
async fn save_settings(app: AppHandle, window: WebviewWindow, url: String, scheme: String) -> Result<(), String> {
    from_settings_window(&window)?;
    const NOT_SAVED: &str = "مقدرناش نحفظ الإعدادات على الجهاز. جرّب تاني";
    let mut next = Settings::parse(&url, &scheme)?;
    let shared = app.state::<Shared>();
    let old = shared.settings();
    next.update_without_asking = old.as_ref().is_some_and(|old| old.update_without_asking);
    link_name::claim(&app, &next.scheme, old.as_ref().map(|old| old.scheme.as_str()))?;
    let dir = app.path().app_config_dir().map_err(|_| NOT_SAVED)?;
    next.write(&dir).map_err(|_| NOT_SAVED)?;
    *shared.settings.lock().unwrap() = Some(next.clone());

    let link = shared.waiting.lock().unwrap().take().and_then(|link| links::launch_url_from(&link, &next));
    let site_changed = old.is_none_or(|old| old.url != next.url);
    show_site(&app, link.or(site_changed.then_some(next.url)));
    let _ = window.destroy();
    Ok(())
}

/// The capability already allows only this window; this keeps it true if that file is ever loosened.
fn from_settings_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == SETTINGS { Ok(()) } else { Err("not allowed".into()) }
}

fn link_in(app: &AppHandle, args: &[String]) -> Option<String> {
    let scheme = app.state::<Shared>().settings().map(|settings| settings.scheme).unwrap_or_default();
    let scheme = if scheme.is_empty() { links::PROTOCOLS[0] } else { &scheme };
    links::deep_link_from_args(args, scheme).map(str::to_string)
}

/// Brings the program forward, on the customer's chat when there is a link.
fn open_link(app: &AppHandle, link: Option<String>) {
    let shared = app.state::<Shared>();
    match shared.settings() {
        Some(settings) => show_site(app, link.and_then(|link| links::launch_url_from(&link, &settings))),
        None => {
            if link.is_some() {
                *shared.waiting.lock().unwrap() = link;
            }
            show_settings(app);
        }
    }
}

fn show_site(app: &AppHandle, target: Option<Url>) {
    match app.get_webview_window(MAIN) {
        Some(window) => {
            if let Some(url) = target {
                let _ = window.navigate(url);
            }
            bring_forward(&window);
        }
        None => {
            if let Some(start) = target.or_else(|| app.state::<Shared>().settings().map(|settings| settings.url)) {
                let _ = build_window(app, start);
            }
        }
    }
}

fn show_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SETTINGS) {
        bring_forward(&window);
        return;
    }
    let _ = WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("index.html".into()))
        .title("إعدادات CWS WhatsApp")
        .inner_size(560.0, 580.0)
        .resizable(false)
        .maximizable(false)
        .center()
        .build();
}

fn build_window(app: &AppHandle, start: Url) -> tauri::Result<()> {
    let nav_app = app.clone();
    let popup_app = app.clone();
    let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::External(start))
        .title("CWS WhatsApp")
        .inner_size(1280.0, 820.0)
        .min_inner_size(900.0, 600.0)
        // Only the chosen site loads inside the app; other links open in the default browser.
        .on_navigation(move |url| {
            let inside = nav_app.state::<Shared>().settings().is_some_and(|settings| links::is_app_url(url, &settings.url));
            if !inside {
                open_external(&nav_app, url);
            }
            inside
        })
        .on_new_window(move |url, _features| {
            open_external(&popup_app, &url);
            NewWindowResponse::Deny
        });
    // WebView2 has its own download bar; on macOS files are saved only if the app says yes.
    #[cfg(target_os = "macos")]
    let window = window.on_download(|_webview, _event| true);
    window.build()?;
    Ok(())
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "فتح CWS WhatsApp", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "الإعدادات", true, None::<&str>)?;
    let update = MenuItem::with_id(app, "update", "دوّر على تحديث…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "خروج", true, None::<&str>)?;
    TrayIconBuilder::new()
        .icon(app.default_window_icon().cloned().expect("bundle icon is configured"))
        .tooltip("CWS WhatsApp")
        .menu(&Menu::with_items(app, &[&open, &settings, &update, &quit])?)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                open_link(tray.app_handle(), None);
            }
        })
        .build(app)?;
    Ok(())
}

/// The usual macOS menu, with the settings where Mac users look for them (⌘,).
#[cfg(target_os = "macos")]
fn build_menu(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::default(app)?;
    if let Some(program) = menu.items()?.first().and_then(|item| item.as_submenu()) {
        program.insert(&MenuItem::with_id(app, "settings", "الإعدادات…", true, Some("Cmd+,"))?, 1)?;
        program.insert(&MenuItem::with_id(app, "update", "دوّر على تحديث…", true, None::<&str>)?, 2)?;
    }
    app.set_menu(menu)?;
    Ok(())
}

fn bring_forward(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn open_external(app: &AppHandle, url: &Url) {
    if matches!(url.scheme(), "http" | "https" | "mailto" | "tel") {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
}
