//! 本机同步目录校验。目录保持打开，Windows 禁止重解析和重命名，文件仅接受同一用户的普通文件。

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(super) fn hold(path: &Path, directory: bool, private: bool) -> io::Result<File> {
    let expected = fs::symlink_metadata(path)?;
    if !(if directory { expected.is_dir() } else { expected.is_file() }) {
        return Err(invalid());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        if directory {
            options.access_mode(0x80 | if private { 0x20000 } else { 0 });
        }
        // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT. No directory delete sharing.
        options.custom_flags(0x0220_0000).share_mode(if directory { 0x03 } else { 0x05 });
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(if cfg!(target_os = "macos") { 0x100 } else { 0x20000 });
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let held = file.metadata()?;
        if held.dev() != expected.dev() || held.ino() != expected.ino() {
            return Err(invalid());
        }
    }
    verify(&file, directory, private)?;
    Ok(file)
}

#[cfg(unix)]
pub(super) fn verify(file: &File, directory: bool, private: bool) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    extern "C" {
        fn geteuid() -> u32;
    }
    let held = file.metadata()?;
    // SAFETY: geteuid reads the current effective account and takes no arguments.
    let own_user = unsafe { geteuid() };
    if (directory && !held.is_dir()) || (!directory && (!held.is_file() || held.nlink() != 1))
        || (private && (held.uid() != own_user || held.mode() & 0o077 != 0)) {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn verify(file: &File, directory: bool, private: bool) -> io::Result<()> {
    windows::verify(file, directory, private)
}

#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, fs::File, io, mem::size_of, os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle}, ptr};

    use super::invalid;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct FileInfo {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size: [u32; 2],
        links: u32,
        index: [u32; 2],
    }

    #[repr(C)]
    struct Acl {
        revision: u8,
        reserved: u8,
        size: u16,
        count: u16,
        reserved2: u16,
    }

    #[repr(C)]
    struct Ace {
        entry_type: u8,
        flags: u8,
        size: u16,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn GetFileInformationByHandle(handle: Handle, info: *mut FileInfo) -> i32;
        fn GetFileType(handle: Handle) -> u32;
        fn LocalFree(allocation: Handle) -> Handle;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn GetTokenInformation(token: Handle, class: i32, data: Handle, size: u32, needed: *mut u32) -> i32;
        fn GetSecurityInfo(handle: Handle, object_type: i32, info: u32, owner: *mut Handle,
            group: *mut Handle, dacl: *mut *mut Acl, sacl: *mut *mut Acl, descriptor: *mut Handle) -> u32;
        fn IsValidSid(sid: Handle) -> i32;
        fn EqualSid(first: Handle, second: Handle) -> i32;
        fn IsWellKnownSid(sid: Handle, kind: i32) -> i32;
        fn IsValidAcl(acl: *mut Acl) -> i32;
        fn GetAce(acl: *mut Acl, index: u32, ace: *mut Handle) -> i32;
    }

    struct LocalMemory(Handle);

    impl Drop for LocalMemory {
        fn drop(&mut self) {
            // SAFETY: GetSecurityInfo allocates this descriptor with LocalAlloc.
            if !self.0.is_null() {
                let _ = unsafe { LocalFree(self.0) };
            }
        }
    }

    fn current_user_sid() -> io::Result<Vec<usize>> {
        let mut handle = ptr::null_mut();
        // SAFETY: Query the current process and pass a valid out pointer for its token.
        if unsafe { OpenProcessToken(GetCurrentProcess(), 0x08, &mut handle) } == 0 {
            return Err(invalid());
        }
        // SAFETY: OpenProcessToken transferred ownership of the handle.
        let token = unsafe { OwnedHandle::from_raw_handle(handle) };
        let mut bytes = 0;
        // SAFETY: The null buffer call obtains the required size for TokenUser.
        let _ = unsafe { GetTokenInformation(token.as_raw_handle(), 1, ptr::null_mut(), 0, &mut bytes) };
        if !(2 * size_of::<usize>()..=4096).contains(&(bytes as usize)) {
            return Err(invalid());
        }
        let mut storage = vec![0_usize; (bytes as usize).div_ceil(size_of::<usize>())];
        // SAFETY: The aligned allocation has space for `bytes` and remains pinned by the Vec.
        if unsafe { GetTokenInformation(token.as_raw_handle(), 1, storage.as_mut_ptr().cast(), bytes, &mut bytes) } == 0 {
            return Err(invalid());
        }
        Ok(storage)
    }

    fn verify_owner_and_access(handle: Handle) -> io::Result<()> {
        let user = current_user_sid()?;
        let current_sid = user[0] as Handle; // The first field of TOKEN_USER is the SID pointer.
        let mut owner = ptr::null_mut();
        let mut acl = ptr::null_mut();
        let mut descriptor = ptr::null_mut();
        // SAFETY: The live handle permits READ_CONTROL and the out pointers are valid.
        let status = unsafe { GetSecurityInfo(handle, 1, 0x05, &mut owner, ptr::null_mut(), &mut acl,
            ptr::null_mut(), &mut descriptor) };
        let _descriptor = LocalMemory(descriptor);
        if status != 0 || owner.is_null() || acl.is_null() || current_sid.is_null() {
            return Err(invalid());
        }
        // SAFETY: Both SIDs are from live OS results and the ACL lives in the descriptor.
        if unsafe { IsValidSid(current_sid) == 0 || IsValidSid(owner) == 0
            || EqualSid(owner, current_sid) == 0 || IsValidAcl(acl) == 0 } {
            return Err(invalid());
        }
        // SAFETY: The validated ACL begins with its fixed-size header.
        let count = unsafe { (*acl).count };
        if !(1..=64).contains(&count) {
            return Err(invalid());
        }
        for index in 0..u32::from(count) {
            let mut raw = ptr::null_mut();
            // SAFETY: GetAce checks the index and returns a pointer within the validated ACL.
            if unsafe { GetAce(acl, index, &mut raw) } == 0 || raw.is_null() {
                return Err(invalid());
            }
            // SAFETY: The header fits within the validated entry, then check SID extent.
            let header = unsafe { &*raw.cast::<Ace>() };
            if header.entry_type != 0 || header.size < 16 {
                return Err(invalid());
            }
            // SAFETY: ACCESS_ALLOWED_ACE has an 8-byte header and mask before its SID.
            let sid = unsafe { raw.cast::<u8>().add(8) };
            let authorities = usize::from(unsafe { sid.add(1).read() });
            if usize::from(header.size) != 16 + authorities * 4 {
                return Err(invalid());
            }
            let sid = sid.cast();
            // SAFETY: The SID has now been bounded to the ACE. The two constants are SYSTEM and Administrators.
            if unsafe { IsValidSid(sid) == 0 || (EqualSid(sid, current_sid) == 0
                && IsWellKnownSid(sid, 22) == 0 && IsWellKnownSid(sid, 26) == 0) } {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(super) fn verify(file: &File, directory: bool, private: bool) -> io::Result<()> {
        let handle = file.as_raw_handle();
        let mut info = FileInfo::default();
        // SAFETY: The handle is live and info has the BY_HANDLE_FILE_INFORMATION layout.
        if unsafe { GetFileType(handle) } != 1 || unsafe { GetFileInformationByHandle(handle, &mut info) } == 0
            || (info.attributes & 0x10 != 0) != directory || info.attributes & 0x400 != 0
            || (!directory && info.links != 1) {
            return Err(invalid());
        }
        if private { verify_owner_and_access(handle)?; }
        Ok(())
    }
}
