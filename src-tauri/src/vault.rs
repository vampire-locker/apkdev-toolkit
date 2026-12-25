//! Store provider tokens under the current OS user. The UI receives only a
//! presence flag. Keys are never placed in preferences, process arguments or logs.
#[cfg(target_os = "macos")]
mod platform {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    type Ref = *mut c_void;
    const SERVICE: &[u8] = b"dev.apkdev.toolkit.ai";
    const NOT_FOUND: i32 = -25300;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainFindGenericPassword(
            chain: Ref,
            sl: u32,
            s: *const u8,
            al: u32,
            a: *const u8,
            len: *mut u32,
            data: *mut Ref,
            item: *mut Ref,
        ) -> i32;
        fn SecKeychainAddGenericPassword(
            chain: Ref,
            sl: u32,
            s: *const u8,
            al: u32,
            a: *const u8,
            len: u32,
            data: *const u8,
            item: *mut Ref,
        ) -> i32;
        fn SecKeychainItemModifyAttributesAndData(
            item: Ref,
            attrs: *const c_void,
            len: u32,
            data: *const u8,
        ) -> i32;
        fn SecKeychainItemFreeContent(attrs: Ref, data: Ref) -> i32;
        fn SecKeychainItemDelete(item: Ref) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(item: Ref);
    }

    fn check(status: i32) -> Result<(), String> {
        if status == 0 {
            Ok(())
        } else {
            Err(crate::i18n::tr_owned(
                format!(
                    "无法访问 macOS 钥匙串（{status}），请检查钥匙串是否已解锁并允许 APKDev 访问。"
                ),
                format!(
                    "Unable to access macOS Keychain ({status}). Make sure your Keychain is unlocked and allows APKDev access."
                ),
            ))
        }
    }

    struct Item(Ref);
    impl Drop for Item {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) }
        }
    }

    fn find(account: &str, read: bool) -> Result<Option<(Item, String)>, String> {
        let mut item = null_mut();
        let mut len = 0;
        let mut data = null_mut();
        // The system writes an owned item reference and, only when requested,
        // an allocated password buffer. Release both with their matching APIs.
        let status = unsafe {
            SecKeychainFindGenericPassword(
                null_mut(),
                SERVICE.len() as u32,
                SERVICE.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                if read { &mut len } else { null_mut() },
                if read { &mut data } else { null_mut() },
                &mut item,
            )
        };
        if status == NOT_FOUND {
            return Ok(None);
        }
        check(status)?;
        if item.is_null() {
            return Err(crate::i18n::tr("无法读取钥匙串条目。", "Unable to read Keychain item.").into());
        }
        let item = Item(item);
        let mut token = String::new();
        if !data.is_null() {
            let bytes =
                unsafe { std::slice::from_raw_parts(data as *const u8, len as usize) }.to_vec();
            unsafe { SecKeychainItemFreeContent(null_mut(), data) };
            token = String::from_utf8(bytes).map_err(|_| {
                crate::i18n::tr(
                    "API Key 格式无效，请重新配置。",
                    "Invalid API key format. Please save it again.",
                )
            })?;
        }
        Ok(Some((item, token)))
    }

    pub fn has(account: &str) -> Result<bool, String> {
        Ok(find(account, false)?.is_some())
    }
    pub fn load(account: &str) -> Result<String, String> {
        find(account, true)?
            .map(|(_, value)| value)
            .ok_or_else(|| {
                crate::i18n::tr(
                    "请先在设置中保存 API Key。",
                    "Please save your API key in Settings first.",
                )
                .into()
            })
    }
    pub fn change(account: &str, key: Option<&str>) -> Result<(), String> {
        let item = find(account, false)?;
        // All byte slices and the retained item live through the synchronous call.
        let result = unsafe {
            match (item, key) {
                (Some((item, _)), Some(value)) => SecKeychainItemModifyAttributesAndData(
                    item.0,
                    null(),
                    value.len() as u32,
                    value.as_ptr(),
                ),
                (None, Some(value)) => SecKeychainAddGenericPassword(
                    null_mut(),
                    SERVICE.len() as u32,
                    SERVICE.as_ptr(),
                    account.len() as u32,
                    account.as_ptr(),
                    value.len() as u32,
                    value.as_ptr(),
                    null_mut(),
                ),
                (Some((item, _)), None) => SecKeychainItemDelete(item.0),
                (None, None) => 0,
            }
        };
        check(result)
    }
}

#[cfg(windows)]
mod platform {
    use std::{ffi::c_void, ptr::null_mut};
    // CREDENTIALW from wincred.h. FILETIME is two 32-bit words.
    #[repr(C)]
    struct Credential {
        flags: u32,
        kind: u32,
        target: *mut u16,
        comment: *mut u16,
        written: [u32; 2],
        size: u32,
        blob: *mut u8,
        persist: u32,
        count: u32,
        attributes: *mut c_void,
        alias: *mut u16,
        user: *mut u16,
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn CredReadW(target: *const u16, kind: u32, flags: u32, out: *mut *mut Credential) -> i32;
        fn CredWriteW(cred: *const Credential, flags: u32) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }
    const GENERIC: u32 = 1;
    const NOT_FOUND: i32 = 1168;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn target(account: &str) -> Vec<u16> {
        wide(&format!("dev.apkdev.toolkit.ai/{account}"))
    }
    fn error(e: std::io::Error) -> String {
        crate::i18n::tr_owned(
            format!("无法访问 Windows 凭据管理器。{e}"),
            format!("Unable to access Windows Credential Manager: {e}"),
        )
    }
    fn read(account: &str, copy: bool) -> Result<Option<String>, String> {
        let mut ptr = null_mut();
        // CredReadW owns the block including CredentialBlob until CredFree.
        if unsafe { CredReadW(target(account).as_ptr(), GENERIC, 0, &mut ptr) } == 0 {
            let e = std::io::Error::last_os_error();
            return if e.raw_os_error() == Some(NOT_FOUND) {
                Ok(None)
            } else {
                Err(error(e))
            };
        }
        let bytes = unsafe {
            let cred = &*ptr;
            let value = if copy && !cred.blob.is_null() {
                std::slice::from_raw_parts(cred.blob, cred.size as usize).to_vec()
            } else {
                Vec::new()
            };
            CredFree(ptr.cast());
            value
        };
        Ok(Some(String::from_utf8(bytes).map_err(|_| {
            crate::i18n::tr(
                "API Key 格式无效，请重新配置。",
                "Invalid API key format. Please save it again.",
            )
        })?))
    }
    pub fn has(account: &str) -> Result<bool, String> {
        Ok(read(account, false)?.is_some())
    }
    pub fn load(account: &str) -> Result<String, String> {
        read(account, true)?.ok_or_else(|| {
            crate::i18n::tr(
                "请先在设置中保存 API Key。",
                "Please save your API key in Settings first.",
            )
            .into()
        })
    }
    pub fn change(account: &str, key: Option<&str>) -> Result<(), String> {
        let mut name = target(account);
        let mut user = wide(account);
        let ok = if let Some(key) = key {
            // CRED_PERSIST_LOCAL_MACHINE persists for this user on this machine.
            let cred = Credential {
                flags: 0,
                kind: GENERIC,
                target: name.as_mut_ptr(),
                comment: null_mut(),
                written: [0; 2],
                size: key.len() as u32,
                blob: key.as_ptr().cast_mut(),
                persist: 2,
                count: 0,
                attributes: null_mut(),
                alias: null_mut(),
                user: user.as_mut_ptr(),
            };
            unsafe { CredWriteW(&cred, 0) }
        } else {
            unsafe { CredDeleteW(name.as_ptr(), GENERIC, 0) }
        };
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            if key.is_some() || e.raw_os_error() != Some(NOT_FOUND) {
                return Err(error(e));
            }
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    pub fn has(_: &str) -> Result<bool, String> {
        Ok(false)
    }
    pub fn load(_: &str) -> Result<String, String> {
        Err(crate::i18n::tr(
            "当前系统暂不支持保存 API Key。",
            "Saving API keys is not supported on this OS.",
        )
        .into())
    }
    pub fn change(_: &str, _: Option<&str>) -> Result<(), String> {
        Err(crate::i18n::tr(
            "当前系统暂不支持保存 API Key。",
            "Saving API keys is not supported on this OS.",
        )
        .into())
    }
}

pub use platform::{change, has, load};
