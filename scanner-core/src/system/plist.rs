//! Zero-dependency native macOS CoreFoundation plist dictionary reader.
//! Handles both binary (`bplist00`) and XML plists without spawning `plutil`.

use std::collections::HashMap;
use std::ffi::{c_void, CStr};
use std::path::Path;

#[derive(Clone, Debug)]
pub enum PlistValue {
    String(String),
    Bool(bool),
    StringArray(Vec<String>),
}

type CFTypeRef = *const c_void;
type CFDataRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFStringRef = *const c_void;
type CFArrayRef = *const c_void;
type CFIndex = isize;
type CFTypeID = usize;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

// cbindgen:ignore
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFDataCreate(allocator: CFTypeRef, bytes: *const u8, length: CFIndex) -> CFDataRef;
    fn CFPropertyListCreateWithData(
        allocator: CFTypeRef,
        data: CFDataRef,
        options: usize,
        format: *mut isize,
        error: *mut CFTypeRef,
    ) -> CFTypeRef;
    fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
    fn CFDictionaryGetTypeID() -> CFTypeID;
    fn CFStringGetTypeID() -> CFTypeID;
    fn CFBooleanGetTypeID() -> CFTypeID;
    fn CFArrayGetTypeID() -> CFTypeID;
    fn CFBooleanGetValue(boolean: CFTypeRef) -> u8;
    fn CFStringCreateWithCString(alloc: CFTypeRef, c_str: *const i8, encoding: u32) -> CFStringRef;
    fn CFDictionaryGetValue(dict: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    fn CFStringGetLength(s: CFStringRef) -> CFIndex;
    fn CFStringGetMaximumSizeForEncoding(length: CFIndex, encoding: u32) -> CFIndex;
    fn CFStringGetCString(s: CFStringRef, buf: *mut i8, buf_size: CFIndex, encoding: u32) -> u8;
    fn CFArrayGetCount(arr: CFArrayRef) -> CFIndex;
    fn CFArrayGetValueAtIndex(arr: CFArrayRef, idx: CFIndex) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
}

unsafe fn cfstring_to_string(s: CFStringRef) -> Option<String> {
    if s.is_null() || CFGetTypeID(s) != CFStringGetTypeID() {
        return None;
    }
    let len = CFStringGetLength(s);
    let max = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
    let mut buf = vec![0u8; max.max(1) as usize];
    if CFStringGetCString(s, buf.as_mut_ptr() as *mut i8, buf.len() as CFIndex, K_CF_STRING_ENCODING_UTF8) == 0 {
        return None;
    }
    let cstr = CStr::from_ptr(buf.as_ptr() as *const i8);
    Some(cstr.to_string_lossy().into_owned())
}

/// Reads selected string/bool/string-array keys from a binary or XML `.plist` file.
pub fn read_plist_keys(path: &Path, keys: &[&str]) -> Option<HashMap<String, PlistValue>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    unsafe {
        let data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as CFIndex);
        if data.is_null() {
            return None;
        }
        let plist = CFPropertyListCreateWithData(std::ptr::null(), data, 0, std::ptr::null_mut(), std::ptr::null_mut());
        CFRelease(data);
        if plist.is_null() {
            return None;
        }
        if CFGetTypeID(plist) != CFDictionaryGetTypeID() {
            CFRelease(plist);
            return None;
        }

        let mut out = HashMap::new();
        for &k in keys {
            let Ok(ckey) = std::ffi::CString::new(k) else {
                continue;
            };
            let cf_key = CFStringCreateWithCString(std::ptr::null(), ckey.as_ptr(), K_CF_STRING_ENCODING_UTF8);
            if cf_key.is_null() {
                continue;
            }
            let val = CFDictionaryGetValue(plist, cf_key);
            CFRelease(cf_key);
            if val.is_null() {
                continue;
            }
            let tid = CFGetTypeID(val);
            if tid == CFStringGetTypeID() {
                if let Some(s) = cfstring_to_string(val) {
                    out.insert(k.to_string(), PlistValue::String(s));
                }
            } else if tid == CFBooleanGetTypeID() {
                out.insert(k.to_string(), PlistValue::Bool(CFBooleanGetValue(val) != 0));
            } else if tid == CFArrayGetTypeID() {
                let n = CFArrayGetCount(val);
                let mut arr = Vec::with_capacity(n.max(0) as usize);
                for i in 0..n {
                    let elem = CFArrayGetValueAtIndex(val, i);
                    if let Some(s) = cfstring_to_string(elem) {
                        arr.push(s);
                    }
                }
                out.insert(k.to_string(), PlistValue::StringArray(arr));
            }
        }
        CFRelease(plist);
        Some(out)
    }
}

pub fn get_str(map: &HashMap<String, PlistValue>, key: &str) -> Option<String> {
    match map.get(key) {
        Some(PlistValue::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

pub fn get_bool(map: &HashMap<String, PlistValue>, key: &str) -> Option<bool> {
    match map.get(key) {
        Some(PlistValue::Bool(b)) => Some(*b),
        _ => None,
    }
}

pub fn get_str_array(map: &HashMap<String, PlistValue>, key: &str) -> Option<Vec<String>> {
    match map.get(key) {
        Some(PlistValue::StringArray(a)) => Some(a.clone()),
        _ => None,
    }
}
