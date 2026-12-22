//! Streamed HTTPS requests through macOS's own URL loading system, so they follow the
//! system proxy, can be stopped at any time and never put a key in a process argument.

use std::ffi::{c_char, c_void, CString};
use std::net::IpAddr;
use std::sync::mpsc::{self, Receiver, Sender};

/// Give up after this long without a byte, and altogether after `TOTAL`.
const IDLE: f64 = 60.0;
const TOTAL: f64 = 300.0;
/// Far above any model list or answer; a runaway reply must not fill memory.
const MAX_REPLY: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum Event {
    Status(u16),
    Data(Vec<u8>),
    Done,
    /// `NSURLError` code and the system's own description.
    Failed(i32, String),
}

pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

/// A running request. Dropping it only lets go; `cancel` stops it.
pub struct Task(*mut c_void);
// NSURLSessionTask may be cancelled and released from any thread.
unsafe impl Send for Task {}

impl Task {
    pub fn cancel(&self) {
        unsafe { pb_net_cancel(self.0) }
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        unsafe { pb_net_release(self.0) }
    }
}

type OnEvent = extern "C" fn(*mut c_void, i32, i32, *const u8, usize);

extern "C" {
    fn pb_net_start(
        method: *const c_char,
        url: *const c_char,
        headers: *const *const c_char,
        count: usize,
        body: *const u8,
        length: usize,
        idle: f64,
        total: f64,
        direct: u32,
        event: OnEvent,
        release: extern "C" fn(*mut c_void),
        context: *mut c_void,
    ) -> *mut c_void;
    fn pb_net_cancel(task: *mut c_void);
    fn pb_net_release(task: *mut c_void);
}

extern "C" fn on_event(
    context: *mut c_void,
    kind: i32,
    code: i32,
    bytes: *const u8,
    length: usize,
) {
    // The session delivers events one at a time and frees the sender only after the last.
    let sender = unsafe { &*context.cast::<Sender<Event>>() };
    let data = if bytes.is_null() {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec()
    };
    let _ = sender.send(match kind {
        0 => Event::Status(u16::try_from(code).unwrap_or(0)),
        1 => Event::Data(data),
        2 => Event::Done,
        _ => Event::Failed(code, String::from_utf8_lossy(&data).into_owned()),
    });
}

extern "C" fn on_release(context: *mut c_void) {
    drop(unsafe { Box::from_raw(context.cast::<Sender<Event>>()) });
}

/// The host of an `http(s)` URL, without credentials, port or brackets.
pub fn host(url: &str) -> Option<&str> {
    let authority = authority(url)?;
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => authority.split(':').next()?,
    };
    (!host.is_empty()).then_some(host)
}

/// The host with its port, as shown to the person before text is sent there.
pub fn authority(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let authority = authority.rsplit('@').next()?;
    (!authority.is_empty()).then_some(authority)
}

/// This Mac, or a machine on the same private network.
pub fn is_local(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback() || matches!(ip.segments()[0], 0xfc00..=0xfdff | 0xfe80..=0xfebf)
        }
        Err(_) => host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local"),
    }
}

/// Keys and selected text only travel encrypted, except to a local server.
pub fn check_url(url: &str) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    let host = host(url).ok_or("接口地址不完整")?;
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("接口地址里有空格".into());
    }
    if authority(url).is_some() && url.split('/').nth(2).is_some_and(|a| a.contains('@')) {
        return Err("不要把账号或密钥写在接口地址里".into());
    }
    if lower.starts_with("https://") || lower.starts_with("http://") && is_local(host) {
        Ok(())
    } else if lower.starts_with("http://") {
        Err("公网接口必须使用 https，否则密钥和文字会明文传输".into())
    } else {
        Err("接口地址要以 https:// 开头".into())
    }
}

pub fn start(request: &Request) -> Result<(Task, Receiver<Event>), String> {
    check_url(&request.url)?;
    let c = |text: &str| CString::new(text).map_err(|_| "接口设置里有无效字符".to_owned());
    let method = c(request.method)?;
    let url = c(&request.url)?;
    let mut headers = Vec::new();
    for (name, value) in &request.headers {
        if value.contains(['\r', '\n']) {
            return Err("密钥里有换行，请重新粘贴".into());
        }
        headers.push(c(name)?);
        headers.push(c(value)?);
    }
    let pointers: Vec<_> = headers.iter().map(|h| h.as_ptr()).collect();
    let direct = host(&request.url).is_some_and(is_local);
    let (tx, rx) = mpsc::channel();
    let context = Box::into_raw(Box::new(tx));
    let task = unsafe {
        pb_net_start(
            method.as_ptr(),
            url.as_ptr(),
            pointers.as_ptr(),
            pointers.len(),
            request.body.as_ptr(),
            request.body.len(),
            IDLE,
            TOTAL,
            u32::from(direct),
            on_event,
            on_release,
            context.cast(),
        )
    };
    if task.is_null() {
        drop(unsafe { Box::from_raw(context) });
        return Err("接口地址无法识别".into());
    }
    Ok((Task(task), rx))
}

/// Run a short request to its end. Never call this on the interface thread.
pub fn fetch(request: &Request) -> Result<(u16, Vec<u8>), (i32, String)> {
    let (task, events) = start(request).map_err(|error| (0, error))?;
    let (mut status, mut body) = (0, Vec::new());
    for event in events {
        match event {
            Event::Status(code) => status = code,
            Event::Data(data) => {
                body.extend_from_slice(&data);
                if body.len() > MAX_REPLY {
                    task.cancel();
                    return Err((0, "接口返回的内容过大".into()));
                }
            }
            Event::Done => return Ok((status, body)),
            Event::Failed(code, message) => return Err((code, message)),
        }
    }
    Err((0, "连接意外中断".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_is_only_for_this_mac_and_its_network() {
        for ok in [
            "https://api.deepseek.com/v1",
            "http://127.0.0.1:3425/v1",
            "http://localhost:11434/v1",
            "http://192.168.1.9:8000",
            "http://[::1]:80/v1",
            "http://studio.local/v1",
        ] {
            assert_eq!(check_url(ok), Ok(()), "{ok}");
        }
        for bad in [
            "http://api.deepseek.com/v1",
            "http://127.0.0.1.evil.com/v1",
            "http://8.8.8.8/v1",
            "http://evil.com@127.0.0.1/",
            "https://key@api.a.com/",
            "ftp://127.0.0.1/",
            "https:///v1",
            "https://a b.com",
            "api.deepseek.com",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
        assert_eq!(
            authority("http://127.0.0.1:3425/v1"),
            Some("127.0.0.1:3425")
        );
        assert_eq!(host("http://127.0.0.1\\@evil.com/"), Some("127.0.0.1"));
    }
}
