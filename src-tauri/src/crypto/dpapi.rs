//! Windows DPAPI (FFI to crypt32.dll) and Chromium `Local State` os_crypt key extraction.

#[cfg(target_os = "windows")]
use std::fs;

#[cfg(target_os = "windows")]
#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[cfg(target_os = "windows")]
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        p_data_in: *const DataBlob,
        sz_data_descr: *const u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut std::ffi::c_void,
        p_prompt_struct: *mut std::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        p_data_in: *const DataBlob,
        ppsz_data_descr: *mut *mut u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut std::ffi::c_void,
        p_prompt_struct: *mut std::ffi::c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[cfg(target_os = "windows")]
pub(super) fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut input = data.to_vec();
    let in_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0x1,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pb_data.is_null() {
        return Err("CryptProtectData a échoué".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let res = slice.to_vec();
    unsafe { LocalFree(out_blob.pb_data as *mut _) };
    Ok(res)
}

#[cfg(target_os = "windows")]
pub(super) fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut input = data.to_vec();
    let in_blob = DataBlob {
        cb_data: input.len() as u32,
        pb_data: input.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0x1,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pb_data.is_null() {
        return Err("CryptUnprotectData a échoué".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let res = slice.to_vec();
    unsafe { LocalFree(out_blob.pb_data as *mut _) };
    Ok(res)
}

#[cfg(target_os = "windows")]
pub(super) fn read_chromium_os_crypt_key() -> Result<[u8; 32], String> {
    let appdata = crate::sandbox::app_data_root();
    for folder in ["gens-launcher", "Gens Launcher"] {
        let ls = appdata.join(folder).join("Local State");
        if let Ok(txt) = fs::read_to_string(&ls)
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt)
            && let Some(b64) = v
                .pointer("/os_crypt/encrypted_key")
                .and_then(|s| s.as_str())
        {
            let mut raw = crate::encoding::base64_decode(b64)?;
            if raw.starts_with(b"DPAPI") {
                raw.drain(0..5);
            }
            let unp = dpapi_unprotect(&raw)?;
            if unp.len() == 32 {
                let mut k = [0u8; 32];
                k.copy_from_slice(&unp);
                return Ok(k);
            }
        }
    }
    Err("Local State Electron introuvable".into())
}
