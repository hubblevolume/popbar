//! Launch at login.
//!
//! On macOS 13+ inside a `.app` bundle, PopBar registers `SMAppService.mainAppService`
//! so macOS launches the full bundle through LaunchServices with consistent TCC
//! attribution. On older macOS versions or bare binaries, it falls back to a
//! per-user LaunchAgent that opens the app bundle (when available) rather than
//! invoking the raw executable directly.

use crate::mac;
use std::fs;
use std::path::{Path, PathBuf};

const LABEL: &str = "com.popbar.app";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginStatus {
    Disabled,
    Enabled,
    RequiresApproval,
}

pub fn plist_path() -> Option<PathBuf> {
    if crate::PREVIEW_BUILD {
        return None;
    }
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LABEL}.plist"))
    })
}

pub fn status() -> LoginStatus {
    if crate::PREVIEW_BUILD {
        return LoginStatus::Disabled;
    }
    if mac::login_item_supported() {
        return match mac::login_item_status() {
            1 => LoginStatus::Enabled,
            2 => LoginStatus::RequiresApproval,
            _ => LoginStatus::Disabled,
        };
    }
    if plist_path().is_some_and(|path| path.exists()) {
        LoginStatus::Enabled
    } else {
        LoginStatus::Disabled
    }
}

#[cfg(test)]
pub fn is_enabled() -> bool {
    !matches!(status(), LoginStatus::Disabled)
}

/// Migrate a legacy `~/Library/LaunchAgents/com.popbar.app.plist` to `SMAppService`
/// without calling `launchctl bootout` on the current process (which may have been
/// spawned by that very LaunchAgent). Removing the plist file ensures the next login
/// uses `SMAppService` cleanly.
pub fn migrate_legacy_agent() {
    if crate::PREVIEW_BUILD {
        return;
    }
    let Some(path) = plist_path() else { return };
    if !mac::login_item_supported() {
        if let Ok(exe) = std::env::current_exe() {
            follow_the_app(&path, &exe);
        }
        return;
    }
    if !path.exists() {
        return;
    }
    if matches!(status(), LoginStatus::Disabled) {
        let _ = mac::login_item_set_enabled(true);
    }
    let _ = fs::remove_file(path);
}

/// The agent holds the path of the app. Point it at this copy when the one it names is gone,
/// or is the app under the name it had before 0.8.
fn follow_the_app(plist: &Path, exe: &Path) {
    let (Some(bundle), Ok(saved)) = (bundle_root(exe), fs::read_to_string(plist)) else {
        return;
    };
    let Some(target) = saved_bundle(&saved) else {
        return;
    };
    let former = target.file_name().is_some_and(|name| name == "PopBar.app");
    if target != bundle && (former || !target.exists()) {
        let _ = fs::write(plist, plist_xml(exe));
    }
}

/// The app bundle that an agent written by `plist_xml` opens.
fn saved_bundle(xml: &str) -> Option<PathBuf> {
    let text = xml
        .split("<string>")
        .skip(1)
        .filter_map(|part| part.split("</string>").next())
        .find(|text| text.starts_with('/') && text.ends_with(".app"))?;
    let path = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    Some(PathBuf::from(path))
}

pub fn set_enabled(enabled: bool) -> Result<LoginStatus, String> {
    if crate::PREVIEW_BUILD {
        return Err("预览版不会修改登录项".to_owned());
    }
    if mac::login_item_supported() {
        if let Some(legacy) = plist_path() {
            let _ = fs::remove_file(legacy);
        }
        mac::login_item_set_enabled(enabled)?;
        return Ok(status());
    }
    let path = plist_path().ok_or_else(|| "找不到用户目录".to_owned())?;
    if !enabled {
        match fs::remove_file(&path) {
            Ok(()) => return Ok(LoginStatus::Disabled),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LoginStatus::Disabled);
            }
            Err(err) => return Err(format!("无法关闭开机自启：{err}")),
        }
    }
    let exe = std::env::current_exe().map_err(|err| format!("找不到程序位置：{err}"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("无法准备 LaunchAgents 文件夹：{err}"))?;
    }
    fs::write(&path, plist_xml(&exe)).map_err(|err| format!("无法写入开机自启设置：{err}"))?;
    if !path.exists() {
        return Err("无法写入开机自启设置".to_owned());
    }
    Ok(LoginStatus::Enabled)
}

fn bundle_root(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    if macos.file_name()? != "MacOS" {
        return None;
    }
    let contents = macos.parent()?;
    if contents.file_name()? != "Contents" {
        return None;
    }
    let bundle = contents.parent()?;
    let is_app = bundle
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
    is_app.then_some(bundle)
}

fn plist_xml(exe: &Path) -> String {
    let (args, assoc) = if let Some(bundle) = bundle_root(exe) {
        (
            format!(
                "\t\t<string>/usr/bin/open</string>\n\
                 \t\t<string>-g</string>\n\
                 \t\t<string>-a</string>\n\
                 \t\t<string>{}</string>\n",
                xml_escape(&bundle.to_string_lossy())
            ),
            format!(
                "\t<key>AssociatedBundleIdentifiers</key>\n\
                 \t<array>\n\
                 \t\t<string>{LABEL}</string>\n\
                 \t</array>\n"
            ),
        )
    } else {
        (
            format!(
                "\t\t<string>{}</string>\n",
                xml_escape(&exe.to_string_lossy())
            ),
            String::new(),
        )
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>{LABEL}</string>\n\
         {assoc}\t<key>ProgramArguments</key>\n\
         \t<array>\n\
         {args}\t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         \t<key>ProcessType</key>\n\
         \t<string>Interactive</string>\n\
         </dict>\n\
         </plist>\n"
    )
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_path_is_escaped() {
        let xml = plist_xml(Path::new("/tmp/a & b/popbar"));
        assert!(xml.contains("<string>/tmp/a &amp; b/popbar</string>"));
        assert!(xml.contains("<key>RunAtLoad</key>"));
    }

    #[test]
    fn app_bundle_plist_uses_open_with_associated_bundle_identifier() {
        let xml = plist_xml(Path::new("/Applications/PopBar.app/Contents/MacOS/PopBar"));
        assert!(xml.contains("<string>/usr/bin/open</string>"));
        assert!(xml.contains("<string>/Applications/PopBar.app</string>"));
        assert!(xml.contains("<key>AssociatedBundleIdentifiers</key>"));
        assert!(xml.contains("<string>com.popbar.app</string>"));
    }

    #[test]
    fn the_agent_follows_the_app_to_its_new_name() {
        let dir = std::env::temp_dir().join(format!("popbar-agent-{}", crate::ai::new_id()));
        fs::create_dir_all(dir.join("Other & Co.app")).unwrap();
        let plist = dir.join("agent.plist");
        let exe = |name: &str| dir.join(name).join("Contents/MacOS/x");
        let new = exe("Shizi.app");
        let target = || saved_bundle(&fs::read_to_string(&plist).unwrap()).unwrap();

        // No agent: starting the app must not turn launch at login on.
        follow_the_app(&plist, &new);
        assert!(!plist.exists());

        // The former name, even while that copy is still there.
        fs::create_dir_all(dir.join("PopBar.app")).unwrap();
        fs::write(&plist, plist_xml(&exe("PopBar.app"))).unwrap();
        follow_the_app(&plist, &new);
        assert_eq!(target(), dir.join("Shizi.app"));

        // A copy that is gone, but not one that is still in use.
        fs::write(&plist, plist_xml(&exe("Gone.app"))).unwrap();
        follow_the_app(&plist, &new);
        assert_eq!(target(), dir.join("Shizi.app"));
        fs::write(&plist, plist_xml(&exe("Other & Co.app"))).unwrap();
        follow_the_app(&plist, &new);
        assert_eq!(target(), dir.join("Other & Co.app"));

        // A bare binary leaves it alone.
        fs::write(&plist, plist_xml(&exe("Gone.app"))).unwrap();
        follow_the_app(&plist, &dir.join("popbar"));
        assert_eq!(target(), dir.join("Gone.app"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_and_removes_the_agent_under_a_temporary_home() {
        if crate::PREVIEW_BUILD {
            assert!(plist_path().is_none());
            assert_eq!(set_enabled(true).unwrap_err(), "预览版不会修改登录项");
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "popbar-login-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let previous = std::env::var_os("HOME");
        std::env::set_var("HOME", &dir);
        assert_eq!(set_enabled(true).unwrap(), LoginStatus::Enabled);
        assert!(is_enabled());
        let content = fs::read_to_string(plist_path().unwrap()).unwrap();
        assert!(content.contains("<key>RunAtLoad</key>"));
        assert_eq!(set_enabled(false).unwrap(), LoginStatus::Disabled);
        assert!(!is_enabled());
        match previous {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
