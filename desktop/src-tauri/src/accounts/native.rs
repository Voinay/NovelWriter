//! 只定位已安装的原生程序，浏览器仅打开经校验的授权地址。子进程树随请求释放。

use super::Provider;
use crate::response::{AppError, AppResult};
use std::{env, path::PathBuf};
use tokio::process::Child;

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
    System::JobObjects::*,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

#[cfg(windows)]
fn desktop_codex() -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr};
    let family: Vec<u16> = "OpenAI.Codex_2p2nqsd0c76g0\0".encode_utf16().collect();
    let mut names = [ptr::null_mut(); 16];
    let mut buf = vec![0u16; 8192];
    let (mut count, mut len) = (names.len() as u32, buf.len() as u32);
    // SAFETY: lengths are in UTF-16 units. The names point into buf until both calls finish.
    if unsafe {
        GetPackagesByPackageFamily(family.as_ptr(), &mut count, names.as_mut_ptr(), &mut len, buf.as_mut_ptr())
    } != 0
    {
        return None;
    }
    for name in names.iter().take(count as usize).filter(|p| !p.is_null()) {
        let mut path = vec![0u16; 32768];
        let mut size = path.len() as u32;
        // SAFETY: name is a NUL terminated string from the OS, path capacity equals size.
        if unsafe { GetPackagePathByFullName(*name, &mut size, path.as_mut_ptr()) } == 0 {
            let end = path.iter().position(|c| *c == 0)?;
            let file = PathBuf::from(OsString::from_wide(&path[..end])).join("app/resources/codex.exe");
            if file.is_absolute() && file.is_file() {
                return Some(file);
            }
        }
    }
    None
}

pub(super) fn executable(provider: Provider) -> AppResult<PathBuf> {
    #[cfg(windows)]
    if provider == Provider::Chatgpt {
        if let Some(binary) = desktop_codex() {
            return Ok(binary);
        }
    }
    let name = match provider {
        Provider::Chatgpt => "codex",
        Provider::Google => "agy",
    };
    let filename = format!("{name}{}", env::consts::EXE_SUFFIX);
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    {
        if provider == Provider::Chatgpt {
            dirs.push(PathBuf::from("/Applications/Codex.app/Contents/Resources"));
        }
        dirs.extend(["/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from));
    }
    if let Some(home) = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        dirs.push(PathBuf::from(&home).join(".local/bin"));
        dirs.push(PathBuf::from(&home).join(".antigravity/bin"));
    }
    dirs.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    find_binary(&dirs, &filename).ok_or_else(|| {
        AppError::not_found(format!(
            "未找到 {filename}。请安装官方 {}，将程序目录加入 PATH 后重启 NovelWriter。",
            provider.title()
        ))
    })
}

fn find_binary(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    let cwd = env::current_dir().ok().and_then(|p| p.canonicalize().ok());
    dirs.iter().filter(|d| d.is_absolute()).find_map(|dir| {
        let file = dir.join(name);
        if !file.is_file() {
            return None;
        }
        let resolved = file.canonicalize().ok()?;
        if resolved.parent() == cwd.as_deref() || resolved.file_name()? != name {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if resolved.metadata().ok()?.permissions().mode() & 0o111 == 0
                || resolved.metadata().ok()?.permissions().mode() & 0o002 != 0
            {
                return None;
            }
        }
        Some(resolved)
    })
}

pub(super) fn open_login(url: &str) -> AppResult<()> {
    #[cfg(windows)]
    let opened = {
        use std::ptr::null;
        let target: Vec<u16> = url.encode_utf16().chain([0]).collect();
        // SAFETY: target is NUL terminated, the default verb receives no other parameters.
        unsafe {
            ShellExecuteW(std::ptr::null_mut(), null(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize
                > 32
        }
    };
    #[cfg(unix)]
    let opened =
        std::process::Command::new(if cfg!(target_os = "macos") { "/usr/bin/open" } else { "/usr/bin/xdg-open" })
            .arg(url)
            .stderr(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .spawn()
            .map(|mut child| {
                std::thread::spawn(move || {
                    let _ = child.wait();
                })
            })
            .is_ok();
    if opened {
        Ok(())
    } else {
        Err(AppError::io("无法打开默认浏览器，请检查系统设置。"))
    }
}

pub(super) struct ProcessTree {
    #[cfg(windows)]
    job: usize,
    #[cfg(unix)]
    group: i32,
}

impl ProcessTree {
    pub(super) fn attach(child: &Child) -> AppResult<Self> {
        let error = || AppError::io("无法隔离账号程序，请检查本机权限。");
        #[cfg(windows)]
        {
            let process = child.raw_handle().ok_or_else(error)?;
            // SAFETY: the child handle is borrowed. Only the job is owned and closed by Self.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Err(error());
                }
                let tree = Self { job: job as usize };
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    std::mem::size_of_val(&info) as u32,
                ) == 0
                    || AssignProcessToJobObject(job, process) == 0
                {
                    return Err(error());
                }
                Ok(tree)
            }
        }
        #[cfg(unix)]
        {
            Ok(Self {
                group: child.id().and_then(|id| i32::try_from(id).ok()).filter(|id| *id > 1).ok_or_else(error)?,
            })
        }
    }
}

impl Drop for ProcessTree {
    fn drop(&mut self) {
        // SAFETY: private job or process group created for this invocation only.
        #[cfg(windows)]
        unsafe {
            CloseHandle(self.job as HANDLE);
        }
        #[cfg(unix)]
        unsafe {
            libc::kill(-self.group, libc::SIGKILL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_relative_or_missing_program() {
        assert!(find_binary(&[PathBuf::from(".")], "codex.exe").is_none());
        assert!(find_binary(&[], "agy").is_none());
    }
}
