//! Windows Credential Manager: the Firestore portal's saved sign-in
//! (`PMCET:portal:<project>`).

use std::ptr::null_mut;

use windows_sys::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The secret stored under `target`. Some tools store UTF-16, this app UTF-8: both are read.
pub fn read(target: &str) -> Option<String> {
    let t = wide(target);
    let mut cred: *mut CREDENTIALW = null_mut();
    // SAFETY: `t` is NUL-terminated and outlives the call; `cred` is freed below.
    let ok = unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) };
    if ok == 0 || cred.is_null() {
        return None;
    }
    // SAFETY: CredReadW succeeded, so `cred` points at a valid CREDENTIALW whose blob has
    // CredentialBlobSize bytes.
    let bytes = unsafe {
        let c = &*cred;
        let v = if c.CredentialBlob.is_null() {
            vec![]
        } else {
            std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        };
        CredFree(cred as *const _);
        v
    };
    let utf16 = bytes.len() >= 2 && bytes.len() % 2 == 0 && bytes.iter().skip(1).step_by(2).all(|&b| b == 0);
    let s = if utf16 {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let s = s.trim_matches(char::from(0)).trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub fn write(target: &str, secret: &str) -> Result<(), String> {
    let t = wide(target);
    let user = wide("PMCET");
    let mut blob = secret.as_bytes().to_vec();
    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: t.as_ptr() as *mut u16,
        Comment: null_mut(),
        LastWritten: unsafe { std::mem::zeroed() },
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: null_mut(),
        TargetAlias: null_mut(),
        UserName: user.as_ptr() as *mut u16,
    };
    // SAFETY: every pointer in `cred` refers to a live buffer for the duration of the call.
    let ok = unsafe { CredWriteW(&cred, 0) };
    if ok == 0 {
        Err("Couldn't save to Windows Credential Manager.".into())
    } else {
        Ok(())
    }
}

pub fn delete(target: &str) -> bool {
    let t = wide(target);
    // SAFETY: `t` is NUL-terminated.
    unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 }
}

