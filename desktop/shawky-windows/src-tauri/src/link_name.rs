//! Makes the link name chosen in the settings open this program.
use crate::links::PROTOCOLS;
use tauri::AppHandle;

const TAKEN: &str = "الاسم ده مستخدم في برنامج تاني على الجهاز. اختار اسم مختلف";
const FAILED: &str = "مقدرناش نسجل اسم الرابط على الجهاز. جرّب تاني";

/// Registers `scheme` and drops `old`. The two built-in names come with the program itself.
pub fn claim(app: &AppHandle, scheme: &str, old: Option<&str>) -> Result<(), String> {
    let custom = !PROTOCOLS.contains(&scheme);
    if custom && platform::belongs_to_another(app, scheme) {
        return Err(TAKEN.into());
    }
    if let Some(old) = old.filter(|old| *old != scheme && !PROTOCOLS.contains(old)) {
        platform::release(app, old);
    }
    if custom {
        platform::register(app, scheme).ok_or(FAILED)?;
    }
    Ok(())
}

#[cfg(windows)]
mod platform {
    use tauri::AppHandle;
    use tauri_plugin_deep_link::DeepLinkExt;
    use windows_registry::CLASSES_ROOT;

    pub fn belongs_to_another(app: &AppHandle, scheme: &str) -> bool {
        CLASSES_ROOT.open(format!("{scheme}\\shell\\open\\command")).is_ok() && !is_ours(app, scheme)
    }

    pub fn register(app: &AppHandle, scheme: &str) -> Option<()> {
        app.deep_link().register(scheme).ok()?;
        is_ours(app, scheme).then_some(())
    }

    pub fn release(app: &AppHandle, scheme: &str) {
        if is_ours(app, scheme) {
            let _ = app.deep_link().unregister(scheme);
        }
    }

    fn is_ours(app: &AppHandle, scheme: &str) -> bool {
        app.deep_link().is_registered(scheme).unwrap_or(false)
    }
}

/// macOS fixes a program's link names when it is built. So a tiny helper, made on this computer
/// with tools that come with macOS, owns the chosen name and passes its links to the program.
#[cfg(target_os = "macos")]
mod platform {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use tauri::{AppHandle, Manager};

    const HELPER: &str = "CWS WhatsApp Link.app";
    const LSREGISTER: &str =
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
    const FIND_OWNER: &str = "function run(argv) { ObjC.import('AppKit'); \
        const url = $.NSWorkspace.sharedWorkspace.URLForApplicationToOpenURL($.NSURL.URLWithString(argv[0] + '://launch')); \
        return url.isNil() ? '' : url.path.js; }";

    pub fn belongs_to_another(app: &AppHandle, scheme: &str) -> bool {
        let owner = owner(scheme);
        !owner.is_empty() && helper(app).is_none_or(|helper| Path::new(&owner) != helper)
    }

    pub fn register(app: &AppHandle, scheme: &str) -> Option<()> {
        let helper = helper(app)?;
        if helper.is_dir() && Path::new(&owner(scheme)) == helper {
            return Some(());
        }
        let folder = helper.parent()?;
        let _ = std::fs::remove_dir_all(&helper);
        std::fs::create_dir_all(folder).ok()?;
        let id = &app.config().identifier;
        let script = format!(
            "on open location theLink\n\
             set cut to offset of \":\" in theLink\n\
             do shell script \"/usr/bin/open -b {id} \" & quoted form of (\"cwswhatsapp\" & text cut thru -1 of theLink)\n\
             end open location\n"
        );
        run(Command::new("/usr/bin/osacompile").arg("-o").arg(&helper).arg("-e").arg(script))?;
        let plist = helper.join("Contents/Info.plist");
        let _ = run(Command::new("/usr/libexec/PlistBuddy").args(["-c", "Delete :CFBundleIdentifier"]).arg(&plist));
        let mut edit = Command::new("/usr/libexec/PlistBuddy");
        for line in [
            format!("Add :CFBundleIdentifier string {id}.link"),
            "Add :LSUIElement bool true".into(),
            "Add :CFBundleURLTypes array".into(),
            "Add :CFBundleURLTypes:0 dict".into(),
            format!("Add :CFBundleURLTypes:0:CFBundleURLName string {id}.link"),
            "Add :CFBundleURLTypes:0:CFBundleURLSchemes array".into(),
            format!("Add :CFBundleURLTypes:0:CFBundleURLSchemes:0 string {scheme}"),
        ] {
            edit.arg("-c").arg(line);
        }
        run(edit.arg(&plist))?;
        run(Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&helper))?;
        run(Command::new(LSREGISTER).arg("-f").arg(&helper))
    }

    pub fn release(app: &AppHandle, _scheme: &str) {
        if let Some(helper) = helper(app).filter(|helper| helper.is_dir()) {
            let _ = run(Command::new(LSREGISTER).arg("-u").arg(&helper));
            let _ = std::fs::remove_dir_all(helper);
        }
    }

    fn helper(app: &AppHandle) -> Option<PathBuf> {
        Some(app.path().app_config_dir().ok()?.join("link").join(HELPER))
    }

    /// The program that opens `scheme://` now, or an empty string.
    fn owner(scheme: &str) -> String {
        Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", FIND_OWNER, scheme])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    }

    fn run(command: &mut Command) -> Option<()> {
        command.output().ok()?.status.success().then_some(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use tauri::AppHandle;

    pub fn belongs_to_another(_: &AppHandle, _: &str) -> bool {
        false
    }
    pub fn register(_: &AppHandle, _: &str) -> Option<()> {
        None
    }
    pub fn release(_: &AppHandle, _: &str) {}
}
