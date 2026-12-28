//! Portable, in-place upgrades. Keep the previous pair on the same volume.
//! Windows allows a running image to be renamed, but not overwritten in place.
use super::{archive::Binaries, Version};
use std::{
    fs,
    io::{self, Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows::{
    core::{w, HSTRING},
    Win32::Storage::FileSystem::*,
};

pub(super) const APP: &str = "Windows Island.exe";
const CLI: &str = "island-dev.exe";
pub(super) const BACKUP: &str = ".island-previous";

fn file_version(path: &Path) -> Option<Version> {
    let path = HSTRING::from(path.as_os_str());
    // SAFETY: query the version resource as data. Keep the backing allocation
    // alive for VerQueryValue and copy the fixed structure before returning.
    unsafe {
        let len = GetFileVersionInfoSizeW(&path, None);
        if len == 0 || len > 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u32; (len as usize).div_ceil(4)];
        GetFileVersionInfoW(&path, 0, len, data.as_mut_ptr().cast()).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut size = 0;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut ptr, &mut size).as_bool()
            || ptr.is_null()
            || (size as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let f = ptr.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if f.dwSignature != 0xfeef04bd || f.dwFileVersionLS as u16 != 0 {
            return None;
        }
        Some(Version(
            (f.dwFileVersionMS >> 16) as u16,
            f.dwFileVersionMS as u16,
            (f.dwFileVersionLS >> 16) as u16,
        ))
    }
}

fn regular(path: &Path, dir: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() == dir && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 => {
            Ok(true)
        }
        Ok(_) => Err(io::Error::other("Unexpected path in update directory")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()
}

pub(super) struct Staged {
    dir: tempfile::TempDir,
    root: PathBuf,
}

pub(super) fn stage(
    root: &Path,
    version: Version,
    binaries: &Binaries,
) -> Result<Staged, &'static str> {
    let err = "Unable to stage update in app folder";
    let dir = tempfile::Builder::new()
        .prefix(".island-update-")
        .tempdir_in(root)
        .map_err(|_| err)?;
    let path = dir.path().join(APP);
    write(&path, &binaries.app).map_err(|_| err)?;
    write(&dir.path().join(CLI), &binaries.cli).map_err(|_| err)?;
    if file_version(&path) != Some(version) {
        return Err("Release and app versions differ");
    }
    Ok(Staged {
        dir,
        root: root.to_owned(),
    })
}

struct Change {
    live: PathBuf,
    old: Option<PathBuf>,
}
pub(crate) struct Installed {
    root: PathBuf,
    changes: Vec<Change>,
}

impl Staged {
    // Verify the exact staged bytes again just before the short swap.
    pub(super) fn install(self, expected: &Binaries) -> Result<Installed, &'static str> {
        for (name, bytes) in [(APP, &expected.app), (CLI, &expected.cli)] {
            let path = self.dir.path().join(name);
            let matches = regular(&path, false).unwrap_or(false)
                && fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64)
                && fs::read(&path).is_ok_and(|data| data == *bytes);
            if !matches {
                return Err("Staged files changed");
            }
        }
        self.swap()
    }
    fn swap(&self) -> Result<Installed, &'static str> {
        let mut installed = Installed {
            root: self.root.clone(),
            changes: Vec::new(),
        };
        let result = (|| -> io::Result<()> {
            let backup = self.root.join(BACKUP);
            if !regular(&backup, true)? {
                fs::create_dir(&backup)?;
            }
            // Install the launcher last so the old app stays available as long as possible.
            for name in [CLI, APP] {
                let live = self.root.join(name);
                let old = backup.join(name);
                let existed = regular(&live, false)?;
                if name == APP && !existed {
                    return Err(io::Error::other("Launcher missing"));
                }
                if existed {
                    regular(&old, false)?;
                    fs::rename(&live, &old)?;
                }
                installed.changes.push(Change {
                    live: live.clone(),
                    old: existed.then_some(old),
                });
                fs::rename(self.dir.path().join(name), &live)?;
            }
            Ok(())
        })();
        if result.is_err() {
            return if installed.rollback().is_ok() {
                Err("Update blocked. Check folder permissions or file locks")
            } else {
                Err("Restore files from .island-previous")
            };
        }
        Ok(installed)
    }
}

impl Installed {
    fn rollback(&mut self) -> io::Result<()> {
        let mut result = Ok(());
        for entry in self.changes.drain(..).rev() {
            let restored = match entry.old {
                Some(old) => fs::rename(old, entry.live),
                None if !entry.live.exists() => Ok(()),
                None => fs::remove_file(entry.live),
            };
            if restored.is_err() {
                result = restored;
            }
        }
        result
    }

    // The old window and single-instance guard must be dropped first. The new
    // process signals only after its tray and first UI update are initialized.
    pub(crate) fn restart(mut self, hidden: bool) -> io::Result<()> {
        let app = self.root.join(APP);
        if start_and_confirm(&app, hidden).is_ok() {
            return Ok(());
        }
        self.rollback()?;
        let mut old = Command::new(&app);
        old.current_dir(&self.root).arg("--update-rolled-back");
        if hidden {
            old.arg("--start-hidden");
        }
        old.spawn()?;
        Ok(())
    }
}

fn start_and_confirm(app: &Path, hidden: bool) -> io::Result<()> {
    let mut command = Command::new(app);
    command
        .arg("--after-update")
        .current_dir(app.parent().unwrap())
        .stdout(Stdio::piped());
    if hidden {
        command.arg("--start-hidden");
    }
    let mut child = command.spawn()?;
    let mut output = child.stdout.take().expect("piped stdout");
    let (tx, rx) = mpsc::channel();
    let reader = thread::Builder::new().spawn(move || {
        let mut buf = [0; 5];
        if output.read_exact(&mut buf).is_ok() && &buf == b"READY" {
            let _ = tx.send(());
        }
    });
    if reader.is_ok() && rx.recv_timeout(Duration::from_secs(18)).is_ok() {
        thread::sleep(Duration::from_millis(700));
        if matches!(child.try_wait(), Ok(None)) {
            return Ok(());
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(io::Error::other("Updated app did not start"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup(with_cli: bool) -> (tempfile::TempDir, Staged) {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(APP), b"old app").unwrap();
        if with_cli {
            fs::write(root.path().join(CLI), b"old cli").unwrap();
        }
        fs::write(root.path().join("island-settings.ini"), b"auto_update=true").unwrap();
        let dir = tempfile::tempdir_in(root.path()).unwrap();
        fs::write(dir.path().join(APP), b"new app").unwrap();
        fs::write(dir.path().join(CLI), b"new cli").unwrap();
        let staged = Staged {
            dir,
            root: root.path().to_owned(),
        };
        (root, staged)
    }
    #[test]
    fn swapping_and_restoring_preserves_settings() {
        for with_cli in [true, false] {
            let (root, staged) = setup(with_cli);
            let read = |name: &str| fs::read(root.path().join(name)).unwrap();
            let mut changed = staged.swap().unwrap();
            assert_eq!(read(APP), b"new app");
            assert_eq!(read(CLI), b"new cli");
            changed.rollback().unwrap();
            assert_eq!(read(APP), b"old app");
            assert_eq!(root.path().join(CLI).exists(), with_cli);
            if with_cli {
                assert_eq!(read(CLI), b"old cli");
            }
            assert_eq!(read("island-settings.ini"), b"auto_update=true");
        }
    }
    #[test]
    fn failed_second_move_restores_both_files() {
        let (root, staged) = setup(true);
        fs::remove_file(staged.dir.path().join(APP)).unwrap();
        assert!(staged.swap().is_err());
        assert_eq!(fs::read(root.path().join(APP)).unwrap(), b"old app");
        assert_eq!(fs::read(root.path().join(CLI)).unwrap(), b"old cli");
    }
    #[test]
    fn changed_stage_never_installed() {
        let (root, staged) = setup(true);
        let expected = Binaries {
            app: b"new app".to_vec(),
            cli: b"new cli".to_vec(),
        };
        fs::write(staged.dir.path().join(CLI), b"bad cli").unwrap();
        assert!(staged.install(&expected).is_err());
        assert_eq!(fs::read(root.path().join(APP)).unwrap(), b"old app");
    }
    #[test]
    #[ignore = "downloads the current private release without installing or executing it"]
    fn private_package() {
        let pkg = crate::update::github::fetch(Version(0, 0, 0))
            .unwrap()
            .unwrap();
        let pair = crate::update::archive::verify(&pkg).unwrap();
        let root = tempfile::tempdir().unwrap();
        let staged = stage(root.path(), pkg.version, &pair).unwrap();
        assert_eq!(
            file_version(&staged.dir.path().join(APP)),
            Some(pkg.version)
        );
        assert!(stage(root.path(), Version(0, 0, 0), &pair).is_err());
        println!(
            "Verified private release v{} and both executables",
            pkg.version
        );
    }
}
