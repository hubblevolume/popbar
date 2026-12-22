//! API keys, kept in the macOS keychain and nowhere else.
//!
//! All keys share one keychain item: PopBar has no Apple developer signature, so macOS may
//! ask for permission again after an update, and one item means one question.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

/// A key belongs to the address it was typed for and is never handed out for another.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Entry {
    origin: String,
    key: String,
}

type Keys = BTreeMap<String, Entry>;

static CACHE: Mutex<Option<Keys>> = Mutex::new(None);
static MEMORY_ONLY: AtomicBool = AtomicBool::new(false);

const NOT_FOUND: i32 = -25300;

/// Captures never touch the real keychain.
pub fn use_memory_only() {
    MEMORY_ONLY.store(true, Ordering::Relaxed);
}

pub fn memory_only() -> bool {
    cfg!(test) || MEMORY_ONLY.load(Ordering::Relaxed)
}

fn service() -> CString {
    let name = if crate::PREVIEW_BUILD {
        "com.popbar.app.preview.ai-keys"
    } else {
        "com.popbar.app.ai-keys"
    };
    CString::new(name).expect("no NUL")
}

fn explain(status: i32) -> String {
    match status {
        -128 | -25293 | -25308 => "没有获得钥匙串许可，无法读取密钥".into(),
        _ => format!("钥匙串出错（{status}）"),
    }
}

fn read() -> Result<Keys, String> {
    if memory_only() {
        return Ok(Keys::new());
    }
    let service = service();
    let (mut bytes, mut length) = (std::ptr::null_mut(), 0usize);
    let status = unsafe { pb_secret_read(service.as_ptr(), &mut bytes, &mut length) };
    if status == NOT_FOUND {
        return Ok(Keys::new());
    }
    if status != 0 || bytes.is_null() {
        return Err(explain(status));
    }
    let data = unsafe { std::slice::from_raw_parts(bytes, length) };
    let keys = serde_json::from_slice(data).map_err(|_| "钥匙串里的密钥记录已损坏".to_owned());
    unsafe { pb_secret_free(bytes, length) };
    keys
}

fn write(keys: &Keys) -> Result<(), String> {
    if memory_only() {
        return Ok(());
    }
    let service = service();
    let status = if keys.is_empty() {
        match unsafe { pb_secret_delete(service.as_ptr()) } {
            NOT_FOUND => 0,
            status => status,
        }
    } else {
        let data = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
        unsafe { pb_secret_write(service.as_ptr(), data.as_ptr(), data.len()) }
    };
    if status == 0 {
        Ok(())
    } else {
        Err(explain(status))
    }
}

/// The key of interface `id`, for requests to `origin` only.
/// May wait for the person to answer a keychain question: not for the interface thread.
pub fn get(id: &str, origin: &str) -> Result<Option<String>, String> {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if cache.is_none() {
        *cache = Some(read()?);
    }
    match cache.as_ref().and_then(|keys| keys.get(id)) {
        Some(entry) if entry.origin == origin => Ok(Some(entry.key.clone())),
        Some(_) => Err("这个接口的地址已经改过，请重新打开结果窗，或重新填写密钥".into()),
        None => Ok(None),
    }
}

/// Save, replace or (with `None`) forget one key, given with its origin. Same caution as
/// [`get`].
pub fn set(id: &str, key: Option<(&str, &str)>) -> Result<(), String> {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    // Without the other keys in hand, writing would erase them.
    let mut keys = match cache.take() {
        Some(keys) => keys,
        None => read()?,
    };
    let before = keys.clone();
    match key {
        Some((origin, key)) => keys.insert(
            id.to_owned(),
            Entry {
                origin: origin.to_owned(),
                key: key.to_owned(),
            },
        ),
        None => keys.remove(id),
    };
    if keys == before {
        *cache = Some(keys);
        return Ok(());
    }
    let written = write(&keys);
    *cache = Some(if written.is_ok() { keys } else { before });
    written
}

/// Forget every key. Works even when macOS will not let PopBar read them.
pub fn clear() -> Result<(), String> {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    write(&Keys::new())?;
    *cache = Some(Keys::new());
    Ok(())
}

extern "C" {
    fn pb_secret_read(
        service: *const std::ffi::c_char,
        bytes: *mut *mut u8,
        length: *mut usize,
    ) -> i32;
    fn pb_secret_write(service: *const std::ffi::c_char, bytes: *const u8, length: usize) -> i32;
    fn pb_secret_delete(service: *const std::ffi::c_char) -> i32;
    fn pb_secret_free(bytes: *mut u8, length: usize);
}
