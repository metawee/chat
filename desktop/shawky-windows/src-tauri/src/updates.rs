//! Looks for a newer version on our releases page and installs it when the person says so.
//! tauri-plugin-updater refuses anything that is not signed with the key in tauri.conf.json.
use crate::Shared;
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

pub const WINDOW: &str = "update";
const PAGE: &str = "https://github.com/metawee/cws-releases/releases";
const FIRST_CHECK: Duration = Duration::from_secs(5);
const NEXT_CHECK: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    #[default]
    Checking,
    Current,
    Available,
    Downloading,
    Failed,
}

#[derive(Clone, Default, Serialize)]
pub struct Shown {
    stage: Stage,
    version: String,
    problem: &'static str,
}

#[derive(Default)]
pub struct Updates {
    shown: Mutex<Shown>,
    found: Mutex<Option<Update>>,
    busy: Mutex<bool>,
}

impl Updates {
    fn show(&self, stage: Stage, version: &str, problem: &'static str) {
        *self.shown.lock().unwrap() = Shown { stage, version: version.into(), problem };
    }

    /// One check or download at a time.
    fn begin(&self) -> bool {
        !std::mem::replace(&mut *self.busy.lock().unwrap(), true)
    }

    fn end(&self) {
        *self.busy.lock().unwrap() = false;
    }
}

fn problem(error: &Error) -> &'static str {
    match error {
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => "الملف اللي نزل مش موقّع مننا، فماتركبش.",
        Error::Reqwest(_) | Error::Network(_) | Error::ReleaseNotFound => "مقدرناش نوصل لصفحة التحديثات. راجع الإنترنت وجرّب تاني.",
        _ => "التحديث ماتركبش، والنسخة الحالية شغالة زي ما هي.",
    }
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            check(&app, false);
            std::thread::sleep(NEXT_CHECK);
        }
    });
}

/// asked: a person is waiting for the answer, so the window opens whatever it is.
pub fn check(app: &AppHandle, asked: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let updates = app.state::<Updates>();
        if updates.begin() {
            updates.show(Stage::Checking, "", "");
            if asked {
                open_window(&app);
            }
            let found = look(&app).await;
            updates.end();
            match found {
                Ok(Some(update)) => {
                    updates.show(Stage::Available, &update.version, "");
                    *updates.found.lock().unwrap() = Some(update);
                    // For a computer nobody sits at: "updateWithoutAsking": true in settings.json
                    if app.state::<Shared>().settings().is_some_and(|settings| settings.update_without_asking) {
                        install(app.clone()).await;
                    } else {
                        open_window(&app);
                    }
                }
                Ok(None) => updates.show(Stage::Current, "", ""),
                Err(error) => {
                    eprintln!("update: {error}");
                    updates.show(Stage::Failed, "", problem(&error));
                }
            }
        } else if asked {
            open_window(&app);
        }
    });
}

async fn look(app: &AppHandle) -> Result<Option<Update>, Error> {
    app.updater()?.check().await
}

async fn install(app: AppHandle) {
    let updates = app.state::<Updates>();
    let Some(update) = updates.found.lock().unwrap().clone() else { return };
    if !updates.begin() {
        return;
    }
    updates.show(Stage::Downloading, &update.version, "");
    // On Windows the installer closes this program and opens the new one, so this never returns there.
    let installed = update.download_and_install(|_, _| {}, || {}).await;
    updates.end();
    match installed {
        Ok(()) => app.restart(),
        Err(error) => {
            eprintln!("update: {error}");
            updates.show(Stage::Failed, "", problem(&error));
        }
    }
}

fn open_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        crate::bring_forward(&window);
        return;
    }
    let _ = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("update.html".into()))
        .title("تحديث CWS WhatsApp")
        .inner_size(440.0, 210.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        .build();
}

/// The capability already allows only this window; this keeps it true if that file is ever loosened.
fn from_update_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == WINDOW { Ok(()) } else { Err("not allowed".into()) }
}

#[tauri::command]
pub fn update_state(app: AppHandle, window: WebviewWindow) -> Result<Shown, String> {
    from_update_window(&window)?;
    Ok(app.state::<Updates>().shown.lock().unwrap().clone())
}

/// install: put the new version in place. page: open the releases page. later: close the window.
#[tauri::command]
pub async fn update_answer(app: AppHandle, window: WebviewWindow, answer: String) -> Result<(), String> {
    from_update_window(&window)?;
    match answer.as_str() {
        "install" => install(app).await,
        "page" => crate::open_external(&app, &tauri::Url::parse(PAGE).map_err(|error| error.to_string())?),
        _ => window.destroy().map_err(|error| error.to_string())?,
    }
    Ok(())
}
