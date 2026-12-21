//! Windows 当前用户范围的 DPAPI。将 Win32 内存所有权封装在此处。
#![cfg(windows)]

use std::{io, ptr, slice};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

fn blob(data: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: data
            .len()
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: data.as_ptr().cast_mut(),
    })
}

pub fn protect(data: &[u8], context: &[u8]) -> io::Result<Vec<u8>> {
    transform(data, context, true)
}

pub fn unprotect(data: &[u8], context: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    transform(data, context, false).map(Zeroizing::new)
}

fn transform(data: &[u8], context: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    let input = blob(data)?;
    let entropy = blob(context)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Win32 只读输入与附加熵，同步调用期间切片有效。禁止交互，不使用机器范围。
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if out.pbData.is_null() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // SAFETY: 成功后 DPAPI 交付 cbData 个可读写字节及独占所有权，清零后交回 LocalFree。
    unsafe {
        let bytes = slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = bytes.to_vec();
        bytes.zeroize();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}

#[test]
fn bound_to_context() {
    let data = protect(b"synthetic", b"vault-A").unwrap();
    assert_eq!(
        unprotect(&data, b"vault-A").unwrap().as_slice(),
        b"synthetic"
    );
    assert!(unprotect(&data, b"vault-B").is_err());
}
