//! 跨平台操作系统安全凭据后端（macOS Keychain / Windows DPAPI / Linux Secret Service）。
//!
//! 安全不变量：macOS 通过 `/usr/bin/security -i` 标准输入写入密文，绝不将令牌放进进程参数列表。

use std::path::Path;
use std::process::{Command, Stdio};

#[cfg(unix)]
use std::io::Write;

#[cfg(not(target_os = "macos"))]
use std::{fs, path::PathBuf};

use crate::response::{AppError, AppResult};

const KEYCHAIN_SERVICE: &str = "com.novelwriter.studio.happyshrimp";
const KEYCHAIN_ACCOUNT: &str = "credentials_v1";

pub fn backend_label() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "macOS Keychain"
    }
    #[cfg(windows)]
    {
        "Windows DPAPI"
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        "Linux Secret Service / 0600"
    }
}

#[cfg(target_os = "macos")]
pub fn platform_load(_dir: &Path) -> AppResult<Option<String>> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-a", KEYCHAIN_ACCOUNT, "-s", KEYCHAIN_SERVICE, "-w"])
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| AppError::io(format!("访问 macOS 钥匙串失败: {e}")))?;
    if out.status.success() {
        let text = String::from_utf8(out.stdout)
            .map_err(|_| AppError::io("读取 macOS 钥匙串编码异常"))?;
        return Ok(Some(text.trim().to_string()));
    }
    if out.status.code() == Some(44)
        || String::from_utf8_lossy(&out.stderr).contains("could not be found")
    {
        return Ok(None);
    }
    Err(AppError::io("读取 macOS 钥匙串失败，请检查系统钥匙串解锁状态。"))
}

#[cfg(target_os = "macos")]
pub fn platform_save(_dir: &Path, encoded: &str) -> AppResult<()> {
    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| AppError::io(format!("启动 macOS 钥匙串写入失败: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let cmd = format!(
            "add-generic-password -U -a {KEYCHAIN_ACCOUNT} -s {KEYCHAIN_SERVICE} -w {encoded}\n"
        );
        stdin
            .write_all(cmd.as_bytes())
            .map_err(|e| AppError::io(format!("写入 macOS 钥匙串失败: {e}")))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| AppError::io(format!("等待 macOS 钥匙串写入失败: {e}")))?;
    if !out.status.success() {
        return Err(AppError::io("保存到 macOS 钥匙串失败，请确认钥匙串已解锁。"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn platform_delete(_dir: &Path) -> AppResult<()> {
    let _ = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-a", KEYCHAIN_ACCOUNT, "-s", KEYCHAIN_SERVICE])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

#[cfg(windows)]
mod win_dpapi {
    use super::*;
    use std::ptr;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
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

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    pub fn protect(plain: &[u8]) -> AppResult<Vec<u8>> {
        let mut input = plain.to_vec();
        let blob_in = DataBlob { cb_data: input.len() as u32, pb_data: input.as_mut_ptr() };
        let mut blob_out = DataBlob { cb_data: 0, pb_data: ptr::null_mut() };
        // SAFETY: blob_in references valid slice memory; blob_out is released via LocalFree.
        let ok = unsafe {
            CryptProtectData(
                &blob_in, ptr::null(), ptr::null(), ptr::null_mut(), ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN, &mut blob_out,
            )
        };
        if ok == 0 || blob_out.pb_data.is_null() {
            return Err(AppError::io("Windows DPAPI 加密凭据失败"));
        }
        // SAFETY: blob_out contains cb_data valid bytes returned by CryptProtectData.
        let out = unsafe { std::slice::from_raw_parts(blob_out.pb_data, blob_out.cb_data as usize).to_vec() };
        unsafe { LocalFree(blob_out.pb_data.cast()); }
        Ok(out)
    }

    pub fn unprotect(cipher: &[u8]) -> AppResult<Vec<u8>> {
        let mut input = cipher.to_vec();
        let blob_in = DataBlob { cb_data: input.len() as u32, pb_data: input.as_mut_ptr() };
        let mut blob_out = DataBlob { cb_data: 0, pb_data: ptr::null_mut() };
        // SAFETY: blob_in references valid slice memory; blob_out is released via LocalFree.
        let ok = unsafe {
            CryptUnprotectData(
                &blob_in, ptr::null_mut(), ptr::null(), ptr::null_mut(), ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN, &mut blob_out,
            )
        };
        if ok == 0 || blob_out.pb_data.is_null() {
            return Err(AppError::io("Windows DPAPI 解密凭据失败，请重新登录。"));
        }
        // SAFETY: blob_out contains cb_data valid bytes returned by CryptUnprotectData.
        let out = unsafe { std::slice::from_raw_parts(blob_out.pb_data, blob_out.cb_data as usize).to_vec() };
        unsafe { LocalFree(blob_out.pb_data.cast()); }
        Ok(out)
    }
}

#[cfg(windows)]
fn dpapi_file(dir: &Path) -> PathBuf {
    dir.join("credentials.dpapi")
}

#[cfg(windows)]
pub fn platform_load(dir: &Path) -> AppResult<Option<String>> {
    let path = dpapi_file(dir);
    if !path.is_file() {
        return Ok(None);
    }
    let cipher = fs::read(&path).map_err(|e| AppError::io(format!("读取凭据失败: {e}")))?;
    let plain = win_dpapi::unprotect(&cipher)?;
    String::from_utf8(plain).map(Some).map_err(|_| AppError::io("解码凭据失败"))
}

#[cfg(windows)]
pub fn platform_save(dir: &Path, encoded: &str) -> AppResult<()> {
    fs::create_dir_all(dir).map_err(|e| AppError::io(format!("创建安全目录失败: {e}")))?;
    let cipher = win_dpapi::protect(encoded.as_bytes())?;
    let path = dpapi_file(dir);
    let tmp = path.with_extension("dpapi.tmp");
    fs::write(&tmp, cipher).map_err(|e| AppError::io(format!("写入 DPAPI 凭据失败: {e}")))?;
    fs::rename(&tmp, &path).map_err(|e| AppError::io(format!("原子保存 DPAPI 凭据失败: {e}")))
}

#[cfg(windows)]
pub fn platform_delete(dir: &Path) -> AppResult<()> {
    let path = dpapi_file(dir);
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_fallback_file(dir: &Path) -> PathBuf {
    dir.join("credentials.enc")
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn platform_load(dir: &Path) -> AppResult<Option<String>> {
    if let Ok(out) = Command::new("secret-tool")
        .args(["lookup", "service", KEYCHAIN_SERVICE, "account", KEYCHAIN_ACCOUNT])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !text.is_empty() {
                return Ok(Some(text));
            }
        }
    }
    let fallback = linux_fallback_file(dir);
    if !fallback.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&fallback)
        .map_err(|e| AppError::io(format!("读取本地隔离凭据失败: {e}")))?;
    Ok(Some(text.trim().to_string()))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn platform_save(dir: &Path, encoded: &str) -> AppResult<()> {
    if let Ok(mut child) = Command::new("secret-tool")
        .args([
            "store", "--label=NovelWriter HappyShrimp",
            "service", KEYCHAIN_SERVICE, "account", KEYCHAIN_ACCOUNT,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(encoded.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            return Ok(());
        }
    }
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir).map_err(|e| AppError::io(format!("创建凭据目录失败: {e}")))?;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    let path = linux_fallback_file(dir);
    fs::write(&path, encoded.as_bytes()).map_err(|e| AppError::io(format!("写入隔离凭据失败: {e}")))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .map_err(|e| AppError::io(format!("设置 0600 权限失败: {e}")))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn platform_delete(dir: &Path) -> AppResult<()> {
    let _ = Command::new("secret-tool")
        .args(["clear", "service", KEYCHAIN_SERVICE, "account", KEYCHAIN_ACCOUNT])
        .status();
    let fallback = linux_fallback_file(dir);
    if fallback.exists() {
        let _ = fs::remove_file(fallback);
    }
    Ok(())
}
