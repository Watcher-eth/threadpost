use super::*;
use std::ffi::{CStr, CString, c_char};
unsafe extern "C" {
    #[cfg(feature = "finder")]
    fn collab_page(json: *const c_char) -> *mut c_char;
    fn collab_allow_alert() -> bool;
    fn collab_reply_alert();
    fn collab_dialog(buttons: *const c_char, message: *const c_char) -> *mut c_char;
}
pub(super) fn dialog(kind: &str, message: &str) -> R<String> {
    let kind = CString::new(kind)?;
    let message = CString::new(message)?;
    // Both strings live through the synchronous call. The result is strdup-owned.
    unsafe {
        let p = collab_dialog(kind.as_ptr(), message.as_ptr());
        check(!p.is_null(), "cancelled")?;
        let answer = CStr::from_ptr(p).to_string_lossy().into_owned();
        libc::free(p.cast());
        Ok(answer)
    }
}

// Both native entry points take no input and retain no Rust references.
pub(super) fn allow_alert() -> bool {
    unsafe { collab_allow_alert() }
}
pub(super) fn reply_alert() {
    unsafe { collab_reply_alert() }
}

#[cfg(feature = "finder")]
pub(super) fn page(data: &str) -> R<String> {
    let data = CString::new(data)?;
    // AppKit runs synchronously and returns a strdup-owned string.
    unsafe {
        let p = collab_page(data.as_ptr());
        check(!p.is_null(), "cancelled")?;
        let answer = CStr::from_ptr(p).to_string_lossy().into_owned();
        libc::free(p.cast());
        Ok(answer)
    }
}
