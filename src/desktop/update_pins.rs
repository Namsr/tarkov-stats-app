//! Keep the resolved, ordinary local path stable through the detached handoff.
//! The child waits on a private anonymous pipe until every pin is duplicated.
use super::{Failure, Result};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Child;
use windows_sys::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE},
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, GetDriveTypeW,
    },
    System::Threading::GetCurrentProcess,
};

pub(super) struct Pins {
    dirs: Vec<File>,
}
fn pin(path: &Path, directory: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT
                | if directory {
                    FILE_FLAG_BACKUP_SEMANTICS
                } else {
                    0
                },
        )
        .open(path)
        .map_err(|_| Failure::Path)?;
    let meta = file.metadata().map_err(|_| Failure::Path)?;
    if meta.is_dir() != directory || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Failure::Path);
    }
    Ok(file)
}
impl Pins {
    pub(super) fn directories(path: &Path, create: bool) -> Result<Self> {
        let mut parts = path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return Err(Failure::Path);
        };
        if !matches!(prefix.kind(), Prefix::Disk(_)) || parts.next() != Some(Component::RootDir) {
            return Err(Failure::Path);
        }
        let mut here = PathBuf::from(prefix.as_os_str());
        here.push(r"\");
        // DRIVE_FIXED; deny network, device namespaces and untrusted removable roots.
        if unsafe { GetDriveTypeW(super::wide_os(here.as_os_str()).as_ptr()) } != 3 {
            return Err(Failure::Path);
        }
        let mut dirs = vec![pin(&here, true)?];
        for part in parts {
            let Component::Normal(name) = part else {
                return Err(Failure::Path);
            };
            here.push(name);
            if create
                && std::fs::symlink_metadata(&here)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                match std::fs::create_dir(&here) {
                    Ok(()) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                    Err(_) => return Err(Failure::Path),
                }
            }
            dirs.push(pin(&here, true)?);
        }
        Ok(Self { dirs })
    }
    pub(super) fn pass(&self, child: &mut Child, path: &Path, app: &Path) -> Result<()> {
        let app_dirs = Self::directories(app.parent().ok_or(Failure::Path)?, false)?;
        // Keep the leaf fixed as well. Rust never follows a linked installer.
        let leaf = pin(path, false)?;
        let duplicate = |f: &File| -> Result<usize> {
            let mut handle: HANDLE = std::ptr::null_mut();
            let ok = unsafe {
                DuplicateHandle(
                    GetCurrentProcess(),
                    f.as_raw_handle(),
                    child.as_raw_handle(),
                    &mut handle,
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS,
                )
            };
            if ok == 0 {
                return Err(Failure::Path);
            }
            Ok(handle as usize)
        };
        // Directory handles stay in the helper until it exits. They are not
        // inheritable by the installer or the reopened journal.
        let mut handles = vec![duplicate(&leaf)?.to_string()];
        for dir in self.dirs.iter().chain(&app_dirs.dirs) {
            handles.push(duplicate(dir)?.to_string());
        }
        let mut pipe = child.stdin.take().ok_or(Failure::Install)?;
        writeln!(pipe, "{}", handles.join(",")).map_err(|_| Failure::Install)
    }
}
