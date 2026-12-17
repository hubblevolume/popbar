//! PopClip-style extensions: discovery, installation and running.
//!
//! The rebuilt app understands the common `.popclipext` bundle shape: a
//! folder with a `Config.json` and an AppleScript or shell script. Actions
//! that pop up in PopClip (Bob, for instance) can therefore be added here
//! and used from the operation bar. Nothing outside the bundle is run.

use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn is_bob(id: &str) -> bool {
    id.eq_ignore_ascii_case("com.ripperhe.popclip.extension.Bob")
}

#[derive(Clone, Debug)]
pub enum ScriptKind {
    AppleScript(PathBuf),
    AppleScriptString(String),
    Shell(PathBuf),
    Unsupported(String),
}

#[derive(Clone, Debug)]
pub struct Extension {
    pub identifier: String,
    pub name: String,
    pub description: String,
    pub script: ScriptKind,
    pub available: bool,
    pub requirement: Option<String>,
}

impl Extension {
    pub fn runnable(&self) -> bool {
        self.available && !matches!(self.script, ScriptKind::Unsupported(_))
    }
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Where extensions can live: the rebuild's own folder first, then the
/// folders the original app uses.
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    dirs.extend(install_dir());
    if let Some(home) = home() {
        dirs.push(
            home.join("Library")
                .join("Application Support")
                .join("PopClip")
                .join("Extensions"),
        );
    }
    dirs.push(PathBuf::from(
        "/Library/Application Support/PopClip/Extensions",
    ));
    dirs
}

pub fn install_dir() -> Option<PathBuf> {
    Some(crate::model::support_dir()?.join("Extensions"))
}

pub fn open_install_dir() -> Result<(), String> {
    let dir = install_dir().ok_or_else(|| "找不到用户扩展目录".to_owned())?;
    fs::create_dir_all(&dir).map_err(|e| format!("无法准备扩展目录：{e}"))?;
    Command::new("/usr/bin/open")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法在访达中打开目录：{e}"))
}

pub fn discover() -> Vec<Extension> {
    let mut found: Vec<Extension> = Vec::new();
    for dir in search_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("popclipext"))
                    .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let Some(extension) = parse_bundle(&path) else {
                continue;
            };
            if !found.iter().any(|e| e.identifier == extension.identifier) {
                found.push(extension);
            }
        }
    }
    found.sort_by_key(|e| e.name.to_lowercase());
    found
}

fn parse_bundle(bundle: &Path) -> Option<Extension> {
    let raw = fs::read_to_string(bundle.join("Config.json")).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    let string = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|key| value.get(*key).and_then(|v| v.as_str()))
            .map(str::to_owned)
    };
    let name = string(&["name", "Extension Name"])?;
    let identifier =
        string(&["identifier", "Extension Identifier"]).unwrap_or_else(|| name.clone());
    let description = string(&["description", "Extension Description"])
        .unwrap_or_else(|| "PopClip 扩展".to_owned());

    let script = if let Some(file) = string(&["applescriptFile", "AppleScript File"]) {
        ScriptKind::AppleScript(bundle.join(file))
    } else if let Some(file) = string(&["shellScriptFile", "Shell Script File"]) {
        ScriptKind::Shell(bundle.join(file))
    } else if let Some(script) = string(&["applescript", "AppleScript"]) {
        ScriptKind::AppleScriptString(script)
    } else if value.get("javascriptFile").is_some() {
        ScriptKind::Unsupported("JavaScript 扩展".to_owned())
    } else {
        ScriptKind::Unsupported("这个扩展没有可运行的脚本".to_owned())
    };

    // Some extensions only make sense with their app installed.
    let app = value.get("app");
    let app_name = app
        .and_then(|a| a.get("name"))
        .and_then(|n| n.as_str())
        .map(str::to_owned);
    let check_installed = app
        .and_then(|a| a.get("checkInstalled"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut available = true;
    let mut requirement = None;
    if check_installed {
        if let Some(app_name) = &app_name {
            if !app_is_installed(app_name) {
                available = false;
                requirement = Some(app_name.clone());
            }
        }
    }

    Some(Extension {
        identifier,
        name,
        description,
        script,
        available,
        requirement,
    })
}

fn app_is_installed(name: &str) -> bool {
    let status = Command::new("open")
        .arg("-Ra")
        .arg(name)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if status.map(|s| s.success()).unwrap_or(false) {
        return true;
    }
    let file = format!("{name}.app");
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(home) = home() {
        roots.push(home.join("Applications"));
    }
    roots.iter().any(|root| root.join(&file).exists())
}

/// Add an extension from a `.popclipext` folder, or from a downloaded
/// `.popclipextz` / `.zip` archive that holds one.
pub fn install(source: &Path) -> Result<String, String> {
    if !source.exists() {
        return Err("找不到这个扩展".to_owned());
    }
    let mut temporary: Option<PathBuf> = None;
    let bundle: PathBuf = if source.is_dir() {
        source.to_path_buf()
    } else if is_archive(source) {
        let dir = unpack_archive(source)?;
        let found =
            find_bundle(&dir, 0).ok_or_else(|| "压缩包里没有 .popclipext 文件夹".to_owned())?;
        temporary = Some(dir);
        found
    } else {
        return Err("请选择一个 .popclipext 文件夹或 .popclipextz 文件".to_owned());
    };
    let result = install_bundle(&bundle);
    if let Some(dir) = temporary {
        let _ = fs::remove_dir_all(dir);
    }
    result
}

fn install_bundle(bundle: &Path) -> Result<String, String> {
    let extension =
        parse_bundle(bundle).ok_or_else(|| "这个扩展里没有可用的 Config.json".to_owned())?;
    let dir = install_dir().ok_or_else(|| "找不到用户目录".to_owned())?;
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建扩展目录：{e}"))?;
    let folder = format!("{}.popclipext", safe_filename(&extension.identifier));
    let destination = dir.join(folder);
    if destination.exists() {
        return Err(format!("{} 已经添加过了", extension.name));
    }
    copy_dir(bundle, &destination).map_err(|e| format!("无法复制扩展：{e}"))?;
    Ok(extension.name)
}

fn is_archive(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("popclipextz") | Some("zip")
    )
}

/// Unpack into a fresh temporary folder using the system's own tools.
fn unpack_archive(archive: &Path) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!(
        "popbar-unpack-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&dir).map_err(|e| format!("无法准备解压目录：{e}"))?;
    let ditto = Command::new("/usr/bin/ditto")
        .arg("-x")
        .arg("-k")
        .arg(archive)
        .arg(&dir)
        .output();
    match ditto {
        Ok(out) if out.status.success() => Ok(dir),
        _ => {
            let unzip = Command::new("/usr/bin/unzip")
                .arg("-q")
                .arg("-o")
                .arg(archive)
                .arg("-d")
                .arg(&dir)
                .output();
            match unzip {
                Ok(out) if out.status.success() => Ok(dir),
                _ => {
                    let _ = fs::remove_dir_all(&dir);
                    Err("无法解压这个扩展文件".to_owned())
                }
            }
        }
    }
}

fn find_bundle(dir: &Path, depth: u32) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let named_bundle = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("popclipext"))
            .unwrap_or(false);
        if named_bundle && path.join("Config.json").exists() {
            return Some(path);
        }
        if path.join("Config.json").exists() {
            return Some(path);
        }
        if depth < 2 {
            subdirs.push(path);
        }
    }
    for sub in subdirs {
        if let Some(found) = find_bundle(&sub, depth + 1) {
            return Some(found);
        }
    }
    None
}

fn safe_filename(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn copy_dir(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Ask for a folder with the system picker and add it. Runs on a worker
/// thread, so the window keeps drawing while the panel is open.
pub fn pick_and_install() -> (String, bool) {
    let output = Command::new("osascript")
        .arg("-e")
        .arg("POSIX path of (choose folder with prompt \"选择要添加的 PopClip 扩展\")")
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if path.is_empty() {
                ("已取消".to_owned(), false)
            } else {
                match install(Path::new(&path)) {
                    Ok(name) => (format!("已添加扩展：{name}"), true),
                    Err(err) => (err, false),
                }
            }
        }
        Ok(_) => ("已取消".to_owned(), false),
        Err(err) => (format!("无法打开选择窗口：{err}"), false),
    }
}

/// Run an AppleScript or shell extension with the selected text.
/// Returns a short message for the toast.
pub fn execute(extension: &Extension, text: &str) -> (String, bool) {
    if !extension.available {
        let app = extension.requirement.clone().unwrap_or_default();
        return (format!("{} 还没有安装", app), false);
    }
    let outcome = match &extension.script {
        ScriptKind::AppleScript(path) => {
            let source = match fs::read_to_string(path) {
                Ok(source) => source,
                Err(err) => return (format!("无法读取 {} 的脚本：{err}", extension.name), false),
            };
            run_applescript(&extension.name, &source, text)
        }
        ScriptKind::Shell(path) => {
            let source = match fs::read_to_string(path) {
                Ok(source) => source,
                Err(err) => return (format!("无法读取 {} 的脚本：{err}", extension.name), false),
            };
            run_shell(&extension.name, &source, text)
        }
        ScriptKind::AppleScriptString(source) => run_applescript(&extension.name, source, text),
        ScriptKind::Unsupported(reason) => (format!("{}：{reason}", extension.name), false),
    };
    if is_bob(&extension.identifier) && outcome.1 {
        // Bob brings its own translation window forward and PopClip itself
        // stays silent, so no “已发送给 Bob” toast is needed.
        (String::new(), true)
    } else {
        outcome
    }
}

fn run_applescript(name: &str, source: &str, text: &str) -> (String, bool) {
    if text.contains('\0') {
        return ("选区含有无法传给扩展的字符".to_owned(), false);
    }
    let code = substitute_applescript(source, text);
    match osascript(&code) {
        Ok(out) if out.status.success() => (format!("已发送给 {name}"), true),
        Ok(out) if automation_denied(&out.stderr) => (
            format!("请在「系统设置 › 隐私与安全性 › 自动化」允许 PopBar 控制 {name}"),
            false,
        ),
        // AppleScript diagnostics may include an argument containing selected text.
        Ok(_) => (format!("{name} 的脚本运行失败"), false),
        Err(err) => (format!("无法运行 {name}：{err}"), false),
    }
}

/// Use stdin, not a temporary script file or argv, for private selection text.
pub(crate) fn osascript(source: &str) -> io::Result<std::process::Output> {
    let mut child = Command::new("/usr/bin/osascript")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let written = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(source.as_bytes());
    let output = child.wait_with_output()?;
    if output.status.success() {
        written?;
    }
    Ok(output)
}

pub(crate) fn automation_denied(stderr: &[u8]) -> bool {
    let reason = String::from_utf8_lossy(stderr);
    reason.contains("-1743") || reason.contains("-1744") || reason.contains("Not authorized")
}

fn run_shell(name: &str, source: &str, text: &str) -> (String, bool) {
    let code = substitute_shell(source, text);
    let path = std::env::temp_dir().join(format!(
        "popbar-extension-{}-{}.sh",
        std::process::id(),
        name.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
    ));
    if let Err(err) = fs::write(&path, code) {
        return (format!("无法准备 {name} 的脚本：{err}"), false);
    }
    let output = Command::new("/bin/sh")
        .arg(&path)
        .env("POPCLIP_TEXT", text)
        .env("POPCLIP_FULL_TEXT", text)
        .output();
    let _ = fs::remove_file(&path);
    match output {
        Ok(out) if out.status.success() => (format!("{name} 已完成"), true),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            let reason = if err.is_empty() {
                "没有说明原因".to_owned()
            } else {
                err
            };
            (format!("{name} 运行失败：{reason}"), false)
        }
        Err(err) => (format!("无法运行 {name}：{err}"), false),
    }
}

/// A multiline selection must still be a single argument to `translate`.
/// Scan only the script, not inserted text that happens to contain a token.
fn substitute_applescript(source: &str, text: &str) -> String {
    let body = applescript_body(text);
    let mut out = String::new();
    let mut rest = source;
    let mut quoted = false;
    let mut line_comment = false;
    let mut block_depth = 0usize;
    while !rest.is_empty() {
        let take = if line_comment {
            let end = rest.find(['\r', '\n']).map_or(rest.len(), |i| i + 1);
            line_comment = false;
            end
        } else if !quoted && rest.starts_with("(*") {
            block_depth += 1;
            2
        } else if block_depth != 0 && rest.starts_with("*)") {
            block_depth -= 1;
            2
        } else if !quoted && block_depth == 0 && rest.starts_with("--") {
            line_comment = true;
            2
        } else if block_depth == 0 {
            if let Some(token) = ["{popclip full text}", "{popclip text}"]
                .into_iter()
                .find(|token| rest.starts_with(token))
            {
                if !quoted {
                    out.push('"');
                }
                out.push_str(&body);
                if !quoted {
                    out.push('"');
                }
                rest = &rest[token.len()..];
                continue;
            }
            let mut chars = rest.chars();
            let ch = chars.next().expect("nonempty script");
            if ch == '"' {
                quoted = !quoted;
            }
            ch.len_utf8()
                + if ch == '\\' && quoted {
                    chars.next().map_or(0, char::len_utf8)
                } else {
                    0
                }
        } else {
            rest.chars().next().expect("nonempty comment").len_utf8()
        };
        out.push_str(&rest[..take]);
        rest = &rest[take..];
    }
    out
}

fn applescript_body(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

fn substitute_shell(source: &str, text: &str) -> String {
    let literal = shell_string(text);
    let mut code = source.to_owned();
    for token in ["{popclip full text}", "{popclip text}"] {
        let mut out = String::with_capacity(code.len());
        let mut rest: &str = &code;
        while let Some(at) = rest.find(token) {
            out.push_str(&rest[..at]);
            let after = &rest[at + token.len()..];
            let before = &rest[..at];
            if before.ends_with('"') && after.starts_with('"') {
                out.push_str(&shell_double_quoted_body(text));
            } else if before.ends_with('\'') && after.starts_with('\'') {
                out.push_str(&text.replace('\'', "'\\''"));
            } else {
                out.push_str(&literal);
            }
            rest = after;
        }
        out.push_str(rest);
        code = out;
    }
    code
}

fn shell_double_quoted_body(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '`' => out.push_str("\\`"),
            _ => out.push(c),
        }
    }
    out
}

fn shell_string(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_inside_quotes_stays_one_literal() {
        let source = "tell application \"Bob\"\n\ttranslate \"{popclip full text}\"\nend tell";
        let code = substitute_applescript(source, "第一行\n第二行 \"引号\"");
        assert_eq!(
            code,
            "tell application \"Bob\"\n\ttranslate \"第一行\\n第二行 \\\"引号\\\"\"\nend tell"
        );
    }

    #[test]
    fn unquoted_token_gets_a_complete_literal() {
        let code = substitute_applescript("set x to {popclip text}", "a\nb");
        assert_eq!(code, "set x to \"a\\nb\"");
    }

    #[test]
    fn token_inside_the_selection_is_not_substituted() {
        let code = substitute_applescript("\"{popclip text}\"", "{popclip full text}");
        assert_eq!(code, "\"{popclip full text}\"");
    }

    #[test]
    fn shell_token_inside_double_quotes_is_escaped() {
        let code = substitute_shell("echo \"{popclip text}\"", "a$b \"c\"");
        assert_eq!(code, "echo \"a\\$b \\\"c\\\"\"");
    }

    #[test]
    fn shell_token_unquoted_gets_a_single_quoted_literal() {
        let code = substitute_shell("say {popclip text}", "it's");
        assert_eq!(code, "say 'it'\\''s'");
    }
}
