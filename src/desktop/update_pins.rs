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
        FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetDriveTypeW, QueryDosDeviceW,
    },
    System::Threading::GetCurrentProcess,
};

pub(super) struct Pins {
    dirs: Vec<File>,
}
fn pin(path: &Path, directory: bool) -> Result<File> {
    pin_access(path, directory, false)
}
fn pin_access(path: &Path, directory: bool, install_target: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        // Actual read/list access participates in Windows share checks; metadata-only is not enough.
        .access_mode(
            FILE_READ_ATTRIBUTES
                | if directory {
                    FILE_LIST_DIRECTORY
                } else {
                    FILE_READ_DATA
                },
        )
        .share_mode(FILE_SHARE_READ | if install_target { FILE_SHARE_WRITE } else { 0 })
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
// Be conservative: a DOS alias to another path can change independently of its
// handles. Support a standard fixed NT volume, not SUBST/network/device aliases.
fn ordinary_volume(target: &[u16]) -> bool {
    let name = String::from_utf16_lossy(target);
    name.strip_prefix(r"\Device\HarddiskVolume")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|c| c.is_ascii_digit()))
}
fn direct_disk(prefix: &std::ffi::OsStr) -> bool {
    let mut buffer = vec![0u16; 32768];
    let len = unsafe {
        QueryDosDeviceW(
            super::wide_os(prefix).as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    } as usize;
    if len == 0 || len > buffer.len() {
        return false;
    }
    let first = buffer[..len].iter().position(|c| *c == 0).unwrap_or(len);
    ordinary_volume(&buffer[..first])
}
impl Pins {
    pub(super) fn directories(path: &Path, create: bool) -> Result<Self> {
        Self::open_directories(path, create, false)
    }
    fn open_directories(path: &Path, create: bool, install_target: bool) -> Result<Self> {
        let mut parts = path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return Err(Failure::Path);
        };
        if !matches!(prefix.kind(), Prefix::Disk(_))
            || !direct_disk(prefix.as_os_str())
            || parts.next() != Some(Component::RootDir)
        {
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
            // Inno renames a new image into this one directory. Keep its identity
            // pinned (no share-delete), but let the installer acquire write access.
            // Every ancestor and every staging component stays read-only.
            dirs.push(pin_access(&here, true, install_target && here == path)?);
        }
        Ok(Self { dirs })
    }
    pub(super) fn pass(&self, child: &mut Child, path: &Path, app: &Path) -> Result<()> {
        let app_dirs = Self::open_directories(app.parent().ok_or(Failure::Path)?, false, true)?;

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn only_a_direct_system_volume_mapping_is_supported() {
        let eligible = |s: &str| ordinary_volume(&s.encode_utf16().collect::<Vec<_>>());
        assert!(eligible(r"\Device\HarddiskVolume3"));
        for alias in [
            r"\??\C:\test",
            r"\Device\Mup\server\folder",
            r"\Device\HarddiskVolume3\test",
            r"\Device\HarddiskVolume",
        ] {
            assert!(!eligible(alias));
        }
    }

    #[test]
    fn transferred_handles_keep_our_fixture_names_stable_until_the_helper_exits() {
        let base = std::env::temp_dir().join(format!(
            "tarkov-share-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir(&base).unwrap();
        let dir = base.join("selected");
        std::fs::create_dir(&dir).unwrap();
        let leaf = dir.join("package.data");
        std::fs::write(&leaf, b"harmless fixture").unwrap();
        let guarded = Pins::directories(&dir, false).unwrap();
        let direct_leaf = pin(&leaf, false).unwrap();
        let check = || {
            for (from, to) in [(&leaf, dir.join("new name")), (&dir, base.join("renamed"))] {
                let error = std::fs::rename(from, to).unwrap_err();
                assert!(
                    matches!(error.raw_os_error(), Some(5 | 32))
                        || error.kind() == ErrorKind::PermissionDenied,
                    "{error}"
                );
            }
        };
        check();
        let ready = base.join("held");
        let done = base.join("done");
        let cmd = "if(![Console]::In.ReadLine()){exit 8}; [IO.File]::WriteAllText($env:TS_QA_HELD,'yes'); for($i=0;$i -lt 400;$i++){if([IO.File]::Exists($env:TS_QA_DONE)){exit 0}; [Threading.Thread]::Sleep(25)}; exit 9";
        let mut helper = Command::new(
            crate::desktop::update::system()
                .unwrap()
                .join(r"WindowsPowerShell\v1.0\powershell.exe"),
        )
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", cmd])
        .env("TS_QA_HELD", &ready)
        .env("TS_QA_DONE", &done)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .unwrap();
        guarded
            .pass(&mut helper, &leaf, &dir.join("mock app"))
            .unwrap();
        drop(direct_leaf);
        drop(guarded);
        let deadline = Instant::now() + Duration::from_secs(8);
        while !ready.exists() && Instant::now() < deadline {
            stdio_wait();
        }
        assert!(ready.exists());
        check(); // Only non-inheritable handles in the helper still own the reservation.
        std::fs::write(&done, b"finish").unwrap();
        assert!(helper.wait().unwrap().success());
        std::fs::rename(&leaf, dir.join("new name")).unwrap();
        std::fs::rename(&dir, base.join("renamed")).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }
    #[test]
    fn install_target_can_update_contents_but_cannot_be_renamed_until_released() {
        let base = std::env::temp_dir().join(format!(
            "tarkov-dest-lock-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir(&base).unwrap();
        let target = base.join("installed");
        let other = base.join("renamed");
        std::fs::create_dir(&target).unwrap();
        let pins = Pins::open_directories(&target, false, true).unwrap();
        let err = std::fs::rename(&target, &other).unwrap_err();
        assert!(matches!(err.raw_os_error(), Some(5 | 32)), "{err}");
        let old = target.join("existing");
        let new = target.join("new");
        std::fs::write(&old, b"previous").unwrap();
        std::fs::write(&new, b"updated").unwrap();
        std::fs::rename(&new, &old).unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"updated");
        drop(pins);
        std::fs::rename(&target, &other).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }
    fn stdio_wait() {
        std::thread::sleep(Duration::from_millis(20));
    }
}
