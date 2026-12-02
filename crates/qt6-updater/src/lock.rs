//! Installation-scoped lease. The Windows file handle stays open across spawn.

use std::{fs::File, io, path::Path};

#[cfg(windows)]
fn lock_path(current: &Path) -> io::Result<std::path::PathBuf> {
    let parent = current.parent().filter(|p| !p.as_os_str().is_empty());
    let folder = std::fs::canonicalize(parent.unwrap_or_else(|| Path::new(".")))?;
    let name = current
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing executable name"))?;
    Ok(folder.join(name).with_extension("exe.update.lock"))
}

pub fn acquire_install_lock(current: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Without sharing permissions only one independent open can succeed.
        // Keep the filesystem entry so deletion cannot split lock ownership.
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(lock_path(current)?)
    }
    #[cfg(not(windows))]
    {
        let _ = current;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows required",
        ))
    }
}

/// The launcher passes the exclusive file handle as the child's standard input.
/// Validate the handle before making any change to the installation.
pub fn verify_inherited_install_lock(current: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        use windows::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, VOLUME_NAME_DOS};
        use windows::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE};
        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) }.map_err(io::Error::other)?;
        let mut name = vec![0u16; 32768];
        let len = unsafe { GetFinalPathNameByHandleW(handle, &mut name, VOLUME_NAME_DOS) } as usize;
        if len == 0 || len >= name.len() {
            return Err(io::Error::last_os_error());
        }
        let name = OsString::from_wide(&name[..len]);
        if !name.eq_ignore_ascii_case(lock_path(current)?.as_os_str()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "wrong update lock",
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = current;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows required",
        ))
    }
}
