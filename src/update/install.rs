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
    time::{Duration, Instant},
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

// The old image can still be executing from .island-previous during rollback.
// Restore from verified copies and keep the complete backup available for a
// manual recovery even if a permanent lock prevents the last step.
pub(crate) struct Installed {
    root: PathBuf,
    original: Vec<(&'static str, Option<Vec<u8>>)>,
}

fn read_original(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = fs::File::open(path)?;
    let limit = 32 * 1024 * 1024;
    let mut data = Vec::new();
    (&mut file).take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(io::Error::other("Original executable too large"));
    }
    Ok(data)
}

// Windows can keep an exited process image busy for a short time. Use a
// single deadline for the entire restore, never spin on unrelated errors.
fn retry_lock(mut action: impl FnMut() -> io::Result<()>, deadline: Instant) -> io::Result<()> {
    loop {
        match action() {
            Err(err)
                if matches!(err.raw_os_error(), Some(5 | 32 | 33)) && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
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
        const BLOCKED: &str = "Update blocked. Check folder permissions or file locks";
        let backup = self.root.join(BACKUP);
        let mut installed = Installed {
            root: self.root.clone(),
            original: Vec::new(),
        };
        // Snapshot both originals before changing either live file. Move the
        // running launcher (Windows will not let us overwrite it in place).
        let snapshot = (|| -> io::Result<()> {
            if !regular(&backup, true)? {
                fs::create_dir(&backup)?;
            }
            for name in [APP, CLI] {
                let live = self.root.join(name);
                let old = backup.join(name);
                let exists = regular(&live, false)?;
                let prior = regular(&old, false)?;
                let bytes = if exists {
                    let bytes = read_original(&live)?;
                    if name == CLI {
                        let copy = self.dir.path().join("previous-cli");
                        write(&copy, &bytes)?;
                        fs::rename(copy, old)?;
                    }
                    Some(bytes)
                } else if name == APP {
                    return Err(io::Error::other("Launcher missing"));
                } else {
                    if prior {
                        fs::remove_file(old)?;
                    }
                    None
                };
                installed.original.push((name, bytes));
            }
            fs::rename(self.root.join(APP), backup.join(APP))
        })();
        snapshot.map_err(|_| BLOCKED)?;
        for name in [CLI, APP] {
            if fs::rename(self.dir.path().join(name), self.root.join(name)).is_err() {
                return if installed.rollback().is_ok() {
                    Err(BLOCKED)
                } else {
                    Err("Update incomplete. Restore both files from .island-previous")
                };
            }
        }
        Ok(installed)
    }
}

impl Installed {
    fn rollback(&self) -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(3);
        let restore = tempfile::tempdir_in(&self.root)?;
        // Prepare both copies before committing either. Never consume the
        // previous pair and never relaunch a file that fails verification.
        for (name, expected) in &self.original {
            if let Some(bytes) = expected {
                write(&restore.path().join(name), bytes)?;
            }
        }
        // Windows can permit renaming a recently exited image while denying
        // replacement in place. Move both aside before restoring either one.
        // If one is still locked, put its companion back and leave the complete
        // backup untouched. A failed move must never launch a mixed pair.
        let displaced = tempfile::tempdir_in(&self.root)?;
        let mut moved = Vec::new();
        for (name, expected) in &self.original {
            let live = self.root.join(name);
            if !regular(&live, false)? {
                continue;
            }
            if let Some(bytes) = expected {
                if read_original(&live).is_ok_and(|live| live == *bytes) {
                    continue;
                }
            }
            let aside = displaced.path().join(name);
            if let Err(err) = retry_lock(|| fs::rename(&live, &aside), deadline) {
                for (previous, path) in moved.into_iter().rev() {
                    fs::rename(previous, path)?;
                }
                return Err(io::Error::new(
                    err.kind(),
                    format!("Could not move {name} aside: {err}"),
                ));
            }
            moved.push((aside, live));
        }
        for (name, expected) in &self.original {
            let live = self.root.join(name);
            if expected.is_some() && !regular(&live, false)? {
                let staged = restore.path().join(name);
                retry_lock(|| fs::rename(&staged, &live), deadline).map_err(|err| {
                    io::Error::new(err.kind(), format!("Could not restore {name}: {err}"))
                })?;
            }
        }
        for (name, expected) in &self.original {
            let live = self.root.join(name);
            let actual = regular(&live, false)?
                .then(|| read_original(&live))
                .transpose()?;
            if actual != *expected {
                return Err(io::Error::other(
                    "Restored files did not match previous installation",
                ));
            }
        }
        Ok(())
    }

    // The old window and single-instance guard must be dropped first. The new
    // process signals only after its tray and first UI update are initialized.
    pub(crate) fn restart(self, hidden: bool) -> io::Result<()> {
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
        retry_lock(
            || old.spawn().map(|_| ()),
            Instant::now() + Duration::from_secs(3),
        )
        .map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("Could not relaunch restored app: {err}"),
            )
        })?;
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
    use std::env;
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
            let changed = staged.swap().unwrap();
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

    fn fixtures() -> &'static (Vec<u8>, Vec<u8>) {
        static EXES: std::sync::OnceLock<(Vec<u8>, Vec<u8>)> = std::sync::OnceLock::new();
        EXES.get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            let compile = |name: &str| {
                let path = dir.path().join(format!("{name}.exe"));
                let result = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
                    .args([
                        "--edition=2021",
                        "--cfg",
                        name,
                        "tests/fixtures/updater.rs",
                        "-o",
                    ])
                    .arg(&path)
                    .output()
                    .unwrap();
                assert!(
                    result.status.success(),
                    "{}",
                    String::from_utf8_lossy(&result.stderr)
                );
                fs::read(path).unwrap()
            };
            (compile("previous"), compile("replacement"))
        })
    }

    fn attempt(scenario: &str) -> (tempfile::TempDir, Installed) {
        let (root, staged) = setup(true);
        let (old, new) = fixtures();
        fs::write(root.path().join(APP), old).unwrap();
        fs::write(root.path().join("scenario.txt"), scenario).unwrap();
        fs::write(staged.dir.path().join(APP), new).unwrap();
        let installed = staged
            .install(&Binaries {
                app: new.clone(),
                cli: b"new cli".to_vec(),
            })
            .unwrap();
        (root, installed)
    }

    fn assert_marker(root: &Path, file: &str, hidden: bool) {
        let expected = if hidden { "hidden" } else { "visible" };
        let start = Instant::now();
        while fs::read_to_string(root.join(file)).as_deref().ok() != Some(expected) {
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "Missing {file} ({expected})"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }

    fn assert_pair(root: &Path, old: bool) {
        let (previous, replacement) = fixtures();
        let (executable, cli) = if old {
            (previous, b"old cli")
        } else {
            (replacement, b"new cli")
        };
        assert!(fs::read(root.join(APP)).unwrap() == *executable);
        assert_eq!(fs::read(root.join(CLI)).unwrap(), cli);
    }

    #[test]
    fn ready_keeps_both_replacements_and_the_backup() {
        for hidden in [false, true] {
            let (root, installed) = attempt("ready");
            installed.restart(hidden).unwrap();
            let root = root.path();
            assert_marker(root, "finished.txt", hidden);
            assert!(!root.join("recovered.txt").exists());
            assert_pair(root, false);
            assert_pair(&root.join(BACKUP), true);
        }
    }

    #[test]
    fn failed_start_relaunches_old_pair_after_early_exit_or_false_ready() {
        for (scenario, hidden) in [("exit", true), ("ready-then-exit", false)] {
            let (root, installed) = attempt(scenario);
            installed.restart(hidden).unwrap();
            let root = root.path();
            assert_marker(root, "attempted.txt", hidden);
            assert_marker(root, "recovered.txt", hidden);
            assert_pair(root, true);
            assert_pair(&root.join(BACKUP), true);
            assert_eq!(
                fs::read(root.join("island-settings.ini")).unwrap(),
                b"auto_update=true"
            );
        }
    }

    #[test]
    fn startup_timeout_restores_and_relaunches_hidden() {
        let (root, installed) = attempt("timeout");
        let start = Instant::now();
        installed.restart(true).unwrap();
        assert!(start.elapsed() >= Duration::from_secs(18));
        assert_marker(root.path(), "attempted.txt", true);
        assert_marker(root.path(), "recovered.txt", true);
        assert_pair(root.path(), true);
    }

    fn hold_open(path: PathBuf) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(path)
            .unwrap()
    }

    #[test]
    fn transient_image_lock_recovers_after_exit() {
        let (root, installed) = attempt("exit");
        let lock = hold_open(root.path().join(APP));
        let unlock = thread::spawn(move || {
            thread::sleep(Duration::from_millis(1250));
            drop(lock);
        });
        installed.restart(true).unwrap();
        unlock.join().unwrap();
        assert_marker(root.path(), "attempted.txt", true);
        assert_marker(root.path(), "recovered.txt", true);
        assert_pair(root.path(), true);
        assert_pair(&root.path().join(BACKUP), true);
    }

    #[test]
    fn permanent_lock_stops_relaunch_and_preserves_both_backup_files() {
        for name in [APP, CLI] {
            let (root, installed) = attempt("exit");
            let lock = hold_open(root.path().join(name));
            let start = Instant::now();
            assert!(installed.restart(false).is_err());
            assert!(start.elapsed() >= Duration::from_secs(3));
            drop(lock);
            assert_marker(root.path(), "attempted.txt", false);
            assert!(!root.path().join("recovered.txt").exists());
            assert_pair(root.path(), false);
            assert_pair(&root.path().join(BACKUP), true);
        }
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
