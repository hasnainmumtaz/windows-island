//! Fetch one stable Windows release using the signed-in GitHub CLI.
//! Keep transport and metadata checks here. The installer verifies the digest.
use super::Version;
use serde_json::Value;
use std::{
    ffi::OsString,
    io::Read,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    System::{Com::CoTaskMemFree, Threading::CREATE_NO_WINDOW},
    UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
};

const REPO: &str = "hasnainmumtaz/windows-island";
const REPO_ID: u64 = 1_514_576_017;
const MAX_ZIP: u64 = 16 * 1024 * 1024;
const NO_CLI: &str = "Install GitHub CLI in Program Files";
const NO_ACCESS: &str = "Check network and gh auth status";
const INVALID: &str = "Invalid release metadata";
const TIMEOUT: &str = "GitHub request timed out";

pub(super) struct Package {
    pub version: Version,
    pub bytes: Vec<u8>,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Asset {
    pub version: Version,
    id: u64,
    size: u64,
    digest: String,
    signature_id: u64,
}

// No executable search in the working directory, user PATH or release archive.
fn cli_dir() -> Result<PathBuf, &'static str> {
    // SAFETY: Shell allocates a NUL-terminated path. Copy it before freeing it.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)
            .map_err(|_| NO_CLI)?;
        let base = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(base).join("GitHub CLI"))
    }
}

fn api(dir: &Path, endpoint: &str, binary_size: Option<u64>) -> Result<Vec<u8>, &'static str> {
    let accept = if binary_size.is_some() {
        "Accept: application/octet-stream"
    } else {
        "Accept: application/vnd.github+json"
    };
    let mut child = Command::new(dir.join("gh.exe"))
        .current_dir(dir)
        .args(["api", "--hostname", "github.com", "-H", accept, endpoint])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_FORCE_TTY")
        .env_remove("GH_DEBUG")
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| NO_CLI)?;

    // Drain concurrently so a full stdout pipe can't block the child. Cap both
    // allocation and elapsed time, including a stalled connection or redirect.
    let limit = binary_size.unwrap_or(1024 * 1024);
    let deadline =
        Instant::now() + Duration::from_secs(if binary_size.is_some() { 60 } else { 15 });
    let mut stdout = child.stdout.take().expect("piped stdout").take(limit + 1);
    let (tx, rx) = mpsc::sync_channel(1);
    let reader = thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.read_to_end(&mut bytes).map(|_| bytes);
        let _ = tx.send(result);
    });
    let result = (|| {
        reader.map_err(|_| NO_ACCESS)?;
        let bytes = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| TIMEOUT)?
            .map_err(|_| NO_ACCESS)?;
        if bytes.len() as u64 > limit {
            return Err(INVALID);
        }
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().map_err(|_| NO_ACCESS)? {
                if !status.success() {
                    return Err(NO_ACCESS);
                }
                if binary_size.is_some_and(|size| size != bytes.len() as u64) {
                    return Err("Incomplete release download");
                }
                return Ok(bytes);
            }
            thread::sleep(Duration::from_millis(25));
        }
        Err(TIMEOUT)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn trusted_repo(repo: &Value) -> bool {
    repo["id"] == REPO_ID && repo["full_name"] == REPO && repo["private"] == true
}

fn select(release: &Value, current: Version) -> Result<Option<Asset>, &'static str> {
    if release["draft"].as_bool().ok_or(INVALID)?
        || release["prerelease"].as_bool().ok_or(INVALID)?
    {
        return Ok(None);
    }
    let tag = release["tag_name"].as_str().ok_or(INVALID)?;
    let Some(version) = tag
        .strip_prefix('v')
        .and_then(|v| v.parse::<Version>().ok())
    else {
        return Ok(None);
    };
    if version <= current || tag != format!("v{version}") {
        return Ok(None);
    }

    let name = format!("Windows-Island-v{version}-windows-x64.zip");
    let signatures = format!("{name}.sig");
    let mut matches = release["assets"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|a| a["name"].as_str() == Some(&signatures));
    let signature = matches.next().ok_or("Missing release signature")?;
    if matches.next().is_some()
        || signature["state"] != "uploaded"
        || signature["size"] != super::signature::SIZE
    {
        return Err(INVALID);
    }
    let signature_id = signature["id"]
        .as_u64()
        .filter(|id| *id != 0)
        .ok_or(INVALID)?;
    let mut entries = release["assets"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|a| a["name"].as_str() == Some(name.as_str()));
    let asset = entries.next().ok_or(INVALID)?;
    if entries.next().is_some() || asset["state"] != "uploaded" {
        return Err(INVALID);
    }
    let id = asset["id"].as_u64().filter(|id| *id != 0).ok_or(INVALID)?;
    let size = asset["size"]
        .as_u64()
        .filter(|size| (1..=MAX_ZIP).contains(size))
        .ok_or(INVALID)?;
    let digest = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(INVALID)?
        .to_ascii_lowercase();
    if id == signature_id {
        return Err(INVALID);
    }
    Ok(Some(Asset {
        signature_id,
        version,
        id,
        size,
        digest,
    }))
}

pub(super) fn latest(current: Version) -> Result<Option<Asset>, &'static str> {
    let dir = cli_dir()?;
    let json = |suffix: &str| -> Result<Value, &'static str> {
        let data = api(&dir, &format!("repos/{REPO}{suffix}"), None)?;
        serde_json::from_slice(&data).map_err(|_| INVALID)
    };
    if !trusted_repo(&json("")?) {
        return Err("Unexpected GitHub repository");
    }
    select(&json("/releases/latest")?, current)
}

pub(super) fn download(asset: &Asset) -> Result<Package, &'static str> {
    let dir = cli_dir()?;
    // Never use a publisher-supplied download URL or any tag as an argument.
    let signed = format!("repos/{REPO}/releases/assets/{}", asset.signature_id);
    let signature = api(&dir, &signed, Some(super::signature::SIZE))?;
    super::signature::verify(asset.version, &asset.digest, &signature)?;
    let endpoint = format!("repos/{REPO}/releases/assets/{}", asset.id);
    let bytes = api(&dir, &endpoint, Some(asset.size))?;
    Ok(Package {
        version: asset.version,
        bytes,
        digest: asset.digest.clone(),
    })
}

#[cfg(test)]
pub(super) fn fetch(current: Version) -> Result<Option<Package>, &'static str> {
    latest(current)?.as_ref().map(download).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OLD: Version = Version(0, 3, 9);

    fn release() -> Value {
        json!({
            "tag_name": "v0.3.10", "prerelease": false, "draft": false,
            "assets": [{
                "name": "Windows-Island-v0.3.10-windows-x64.zip",
                "id": 42, "size": 300, "state": "uploaded",
                "digest": format!("sha256:{}", "ba".repeat(32))
            },{
                "name": "Windows-Island-v0.3.10-windows-x64.zip.sig",
                "id": 41, "size": 64, "state": "uploaded"
            }]
        })
    }

    #[test]
    fn changed_release_while_busy_never_downloads_stale_bytes() {
        use super::super::{prepare, Candidate};
        let asset = select(&release(), OLD).unwrap().unwrap();
        let refresh = |new: Option<Asset>| {
            prepare(PathBuf::new(), asset.clone(), || Ok(new.clone())).unwrap()
        };
        assert!(refresh(None).is_none());
        for replacement in [
            Asset {
                version: Version(0, 3, 11),
                ..asset.clone()
            },
            Asset {
                signature_id: 75,
                ..asset.clone()
            },
            Asset {
                id: 43,
                ..asset.clone()
            },
            Asset {
                size: 301,
                ..asset.clone()
            },
            Asset {
                digest: "ab".repeat(32),
                ..asset.clone()
            },
        ] {
            assert!(
                matches!(refresh(Some(replacement.clone())), Some(Candidate::Offered(a)) if a == replacement)
            );
        }
    }

    #[test]
    fn deferred_offer_expires_during_activity() {
        use super::super::{Board, Phase, Updates};
        let mut updates = Updates::new(false);
        updates.ready = select(&release(), OLD).unwrap();
        updates.next = Instant::now();
        updates.quiet_since = Some(Instant::now());
        assert!(updates
            .tick(false, true, Phase::Ready, &Board::new())
            .is_none());
        assert!(updates.ready.is_none() && updates.quiet_since.is_none());
        assert!(updates.status().contains("expired"));
    }

    #[test]
    fn pins_private_repository_identity() {
        let repo = json!({"id": REPO_ID, "full_name": REPO, "private": true});
        assert!(trusted_repo(&repo));
        for (field, value) in [
            ("id", json!(1)),
            ("full_name", json!("other/windows-island")),
            ("private", json!(false)),
        ] {
            let mut changed = repo.clone();
            changed[field] = value;
            assert!(!trusted_repo(&changed));
        }
    }

    #[test]
    fn requires_one_distinct_signature_for_the_exact_archive() {
        let mut unsigned = release();
        let signature = unsigned["assets"].as_array_mut().unwrap().pop().unwrap();
        assert!(select(&unsigned, OLD).is_err());
        let mut duplicate = release();
        duplicate["assets"].as_array_mut().unwrap().push(signature);
        assert!(select(&duplicate, OLD).is_err());
        for (key, value) in [
            ("id", json!(0)),
            ("id", json!(42)),
            ("name", json!("other.zip.sig")),
            ("size", json!(63)),
            ("size", json!(65)),
            ("state", json!("open")),
        ] {
            let mut changed = release();
            changed["assets"][1][key] = value;
            assert!(select(&changed, OLD).is_err(), "{key}");
        }
    }

    #[test]
    fn only_newer_stable_versions() {
        let r = release();
        let a = select(&r, OLD).unwrap().unwrap();
        assert_eq!(a.version, Version(0, 3, 10));
        assert_eq!(a.id, 42);
        assert_eq!(a.digest, "ba".repeat(32));
        for current in [a.version, Version(1, 0, 0)] {
            assert!(select(&r, current).unwrap().is_none());
        }
        for (key, value) in [
            ("prerelease", json!(true)),
            ("draft", json!(true)),
            ("tag_name", json!("v0.4.0-beta")),
            ("tag_name", json!("0.4.0")),
        ] {
            let mut changed = r.clone();
            changed[key] = value;
            assert!(select(&changed, OLD).unwrap().is_none());
        }
    }

    #[test]
    fn rejects_ambiguous_or_malformed_assets() {
        let mut duplicate = release();
        let copy = duplicate["assets"][0].clone();
        duplicate["assets"].as_array_mut().unwrap().push(copy);
        assert!(select(&duplicate, OLD).is_err());
        for (key, value) in [
            ("name", json!("other.zip")),
            ("state", json!("open")),
            ("id", json!("42")),
            ("id", json!(0)),
            ("size", json!(0)),
            ("size", json!(MAX_ZIP + 1)),
            ("digest", Value::Null),
            ("digest", json!("sha256:ff")),
            ("digest", json!(format!("sha256:{}", "z".repeat(64)))),
        ] {
            let mut r = release();
            r["assets"][0][key] = value;
            assert!(select(&r, OLD).is_err(), "{key}");
        }
    }

    #[test]
    #[ignore = "requires signed-in GitHub CLI with private repo access"]
    fn private_download() {
        let package = fetch(Version(0, 0, 0)).unwrap().expect("published release");
        assert!(package.bytes.starts_with(b"PK\x03\x04"));
        assert_eq!(package.digest.len(), 64);
    }
}
