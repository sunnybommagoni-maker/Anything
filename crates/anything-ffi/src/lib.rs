//! C-ABI FFI surface for integrating Anything identity, pairing URI parsing,
//! and path-safety verification into iOS/Swift, C, and mobile wrappers.

use std::ffi::{CStr, CString};
use std::os::raw::c_char;

use anything_protocol::{parse_pairing_uri, sanitize_relative_path};
use anything_security::DeviceIdentity;

/// Generates a fresh Ed25519 identity summary JSON string. Caller must free with [`anything_free_string`].
#[no_mangle]
pub extern "C" fn anything_generate_identity_json() -> *mut c_char {
    let id = DeviceIdentity::generate();
    let json = serde_json::json!({
        "device_id": id.device_id(),
        "fingerprint_hex": id.fingerprint_hex(),
        "fingerprint_short": id.fingerprint_short(),
        "public_key_hex": id.public_key_hex(),
    })
    .to_string();
    into_c_string(json)
}

/// Validates and parses an `anything://pair?...` QR URI into JSON, or returns NULL on invalid URI.
#[no_mangle]
pub unsafe extern "C" fn anything_parse_pairing_uri_json(uri: *const c_char) -> *mut c_char {
    if uri.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(s) = CStr::from_ptr(uri).to_str() else {
        return std::ptr::null_mut();
    };
    let Ok(payload) = parse_pairing_uri(s) else {
        return std::ptr::null_mut();
    };
    match serde_json::to_string(&payload) {
        Ok(json) => into_c_string(json),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Validates an untrusted relative file path; returns canonical safe path or NULL if unsafe.
#[no_mangle]
pub unsafe extern "C" fn anything_sanitize_relative_path(raw: *const c_char) -> *mut c_char {
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let Ok(s) = CStr::from_ptr(raw).to_str() else {
        return std::ptr::null_mut();
    };
    match sanitize_relative_path(s) {
        Ok(clean) => into_c_string(clean),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Frees a string returned by `anything_*` FFI functions.
#[no_mangle]
pub unsafe extern "C" fn anything_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

fn into_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_identity_and_path_sanitization() {
        unsafe {
            let id_ptr = anything_generate_identity_json();
            assert!(!id_ptr.is_null());
            let id_str = CStr::from_ptr(id_ptr).to_str().unwrap().to_string();
            assert!(id_str.contains("device_id"));
            anything_free_string(id_ptr);

            let bad = CString::new("../../etc/passwd").unwrap();
            assert!(anything_sanitize_relative_path(bad.as_ptr()).is_null());

            let good = CString::new("docs/notes.txt").unwrap();
            let clean_ptr = anything_sanitize_relative_path(good.as_ptr());
            assert!(!clean_ptr.is_null());
            assert_eq!(CStr::from_ptr(clean_ptr).to_str().unwrap(), "docs/notes.txt");
            anything_free_string(clean_ptr);
        }
    }
}
