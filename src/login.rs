//! Launch at login.
//!
//! macOS loads every `~/Library/LaunchAgents/*.plist` when the person logs
//! in, so switching this on writes a small per-user agent that starts this
//! same program, and switching it off removes it again. Nothing is started
//! right away, so toggling the switch never opens a second window.

use std::fs;
use std::path::PathBuf;

const LABEL: &str = "com.popbar.app";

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

pub fn is_enabled() -> bool {
    plist_path().map(|path| path.exists()).unwrap_or(false)
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if crate::PREVIEW_BUILD {
        return Err("预览版不会修改登录项".to_owned());
    }
    let path = plist_path().ok_or_else(|| "找不到用户目录".to_owned())?;
    if !enabled {
        match fs::remove_file(&path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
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
    Ok(())
}

fn plist_xml(exe: &std::path::Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>{LABEL}</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>{}</string>\n\
         \t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         \t<key>ProcessType</key>\n\
         \t<string>Interactive</string>\n\
         </dict>\n\
         </plist>\n",
        xml_escape(&exe.to_string_lossy())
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
        let xml = plist_xml(std::path::Path::new("/tmp/a & b/popbar"));
        assert!(xml.contains("<string>/tmp/a &amp; b/popbar</string>"));
        assert!(xml.contains("<key>RunAtLoad</key>"));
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
        set_enabled(true).unwrap();
        assert!(is_enabled());
        let content = fs::read_to_string(plist_path().unwrap()).unwrap();
        assert!(content.contains("<key>RunAtLoad</key>"));
        set_enabled(false).unwrap();
        assert!(!is_enabled());
        match previous {
            Some(value) => std::env::set_var("HOME", value),
            None => std::env::remove_var("HOME"),
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
