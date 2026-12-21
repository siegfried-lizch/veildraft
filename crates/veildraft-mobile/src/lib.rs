//! Native UTF-8 bridge. Only this module deals with foreign pointers.
use std::{
    ffi::{CStr, CString, c_char},
    panic::catch_unwind,
};
use veildraft_app::mobile::Bus;
use zeroize::Zeroize;

static BUS: Bus = Bus::new();

/// # Safety
/// Input must be null or a readable NUL-terminated string for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vd_call(json: *const c_char) -> *mut c_char {
    let reply = catch_unwind(|| {
        let bytes = if json.is_null() {
            &[][..]
        } else {
            // SAFETY: valid until this synchronous call returns.
            unsafe { CStr::from_ptr(json) }.to_bytes()
        };
        let request = zeroize::Zeroizing::new(bytes.to_vec());
        BUS.call(&request).to_string()
    })
    .ok()
    .and_then(|s| CString::new(s).ok());
    reply
        .unwrap_or_else(|| c"{\"v\":1,\"id\":\"\",\"ok\":false,\"error\":{\"code\":\"ERR_INTERNAL\",\"title\":\"Error\",\"message\":\"Command failed\",\"retryable\":false}}".to_owned())
        .into_raw()
}

/// # Safety
/// Input must be null or a readable NUL-terminated string for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vd_cancel(task_id: *const c_char) -> i32 {
    if task_id.is_null() {
        return -1;
    }
    catch_unwind(|| {
        // SAFETY: the caller keeps the bytes alive for this call.
        unsafe { CStr::from_ptr(task_id) }
            .to_str()
            .map_or(-1, |id| i32::from(BUS.cancel(id)))
    })
    .unwrap_or(-1)
}

/// # Safety
/// Accepts null or an unchanged, still-owned vd_call result exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vd_free(result: *mut c_char) {
    if !result.is_null() {
        // SAFETY: exclusive ownership transferred back by the caller.
        unsafe { CString::from_raw(result) }
            .into_bytes_with_nul()
            .zeroize();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn vd_version() -> *const c_char {
    concat!(
        r#"{"abiVersion":1,"appVersion":""#,
        env!("CARGO_PKG_VERSION"),
        r#"","coreSchemaVersion":1,"features":{"pdf":false,"nerLite":true,"nerLarge":false}}"#,
        "\0"
    )
    .as_ptr()
    .cast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::ptr;

    fn call(request: &CStr) -> Value {
        // SAFETY: live C string and a single matching release.
        unsafe {
            let response = vd_call(request.as_ptr());
            assert!(!response.is_null());
            let value = serde_json::from_slice(CStr::from_ptr(response).to_bytes()).unwrap();
            vd_free(response);
            value
        }
    }
    #[test]
    fn version_ownership_and_envelopes() {
        // SAFETY: static version string, null handling and live test inputs.
        unsafe {
            let ver: Value =
                serde_json::from_slice(CStr::from_ptr(vd_version()).to_bytes()).unwrap();
            assert_eq!(ver["abiVersion"], 1);
            assert_eq!(
                ver["features"],
                json!({"pdf":false,"nerLite":true,"nerLarge":false})
            );
            assert_eq!(vd_cancel(ptr::null()), -1);
            assert_eq!(vd_cancel(c"\xff".as_ptr()), -1);
            assert_eq!(vd_cancel(c"absent".as_ptr()), 0);
            vd_free(ptr::null_mut());
            vd_free(vd_call(ptr::null()));
        }
        for bad in [
            c"{",
            c"\xff",
            c"{\"id\":\"x\",\"v\":2,\"cmd\":\"mobile_init\"}",
            c"{\"v\":1,\"id\":\"y\",\"cmd\":\"unknown\"}",
        ] {
            let response = call(bad);
            assert_eq!(response["error"]["code"], "ERR_PROTOCOL_ERROR");
            assert_eq!(response["ok"], false);
        }
        let req = CString::new(json!({"v":1,"id":"请求1","cmd":"quick_list_batches"}).to_string())
            .unwrap();
        let response = call(&req);
        assert_eq!(response["id"], "请求1");
        assert_eq!(response["error"]["code"], "ERR_MOBILE_NOT_INITIALIZED");
    }
}
