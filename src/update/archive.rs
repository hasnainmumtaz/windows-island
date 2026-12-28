//! Verify the authenticated release digest before parsing any ZIP metadata.
use super::github::Package;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use zip::ZipArchive;

const APP: &str = "Windows Island.exe";
const CLI: &str = "island-dev.exe";
const LIMIT: u64 = 32 * 1024 * 1024;
const INVALID: &str = "Invalid Windows Island release archive";

pub(super) struct Binaries {
    pub app: Vec<u8>,
    pub cli: Vec<u8>,
}

pub(super) fn verify(pkg: &Package) -> Result<Binaries, &'static str> {
    if format!("{:x}", Sha256::digest(&pkg.bytes)) != pkg.digest {
        return Err("Release checksum mismatch");
    }
    // ZipArchive indexes by name and can collapse duplicate entries. Also
    // check the two entry counts in our classic, single-disk, comment-free ZIP.
    let end = pkg.bytes.last_chunk::<22>().ok_or(INVALID)?;
    if !end.starts_with(b"PK\x05\x06\0\0\0\0\x02\0\x02\0") || end[20..] != [0, 0] {
        return Err(INVALID);
    }
    let mut zip = ZipArchive::new(Cursor::new(&pkg.bytes)).map_err(|_| INVALID)?;
    if zip.len() != 2 || zip.has_overlapping_files().unwrap_or(true) {
        return Err(INVALID);
    }
    // Never derive destination paths from untrusted entry names.
    let mut read = |name: &str| {
        let file = zip.by_name(name).map_err(|_| INVALID)?;
        let size = file.size();
        if file.name_raw() != name.as_bytes()
            || !file.is_file()
            || file.encrypted()
            || file
                .unix_mode()
                .is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000))
            || size > LIMIT
        {
            return Err(INVALID);
        }
        let mut bytes = Vec::new();
        file.take(size + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 != size || !is_x64_exe(&bytes) {
            return Err(INVALID);
        }
        Ok(bytes)
    };
    Ok(Binaries {
        app: read(APP)?,
        cli: read(CLI)?,
    })
}

// Sanity check the DOS signature, PE offset, AMD64 COFF header and PE32+ magic.
fn is_x64_exe(bytes: &[u8]) -> bool {
    let Some(dos) = bytes.first_chunk::<64>() else {
        return false;
    };
    let offset = u32::from_le_bytes(dos[60..].try_into().unwrap()) as usize;
    let Some(pe) = bytes.get(offset..) else {
        return false;
    };
    dos.starts_with(b"MZ")
        && offset >= dos.len()
        && pe.len() >= 26
        && pe.starts_with(b"PE\0\0\x64\x86")
        && u16::from_le_bytes([pe[22], pe[23]]) & 0x2002 == 0x0002
        && pe[24..26] == [0x0b, 0x02]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::Version;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn exe() -> Vec<u8> {
        let mut b = vec![0; 256];
        b[..2].copy_from_slice(b"MZ");
        b[60] = 64;
        b[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        b[86] = 2;
        b[88..90].copy_from_slice(&[0x0b, 0x02]);
        b
    }

    fn package(bytes: Vec<u8>) -> Package {
        Package {
            version: Version(1, 0, 0),
            digest: format!("{:x}", Sha256::digest(&bytes)),
            bytes,
        }
    }

    fn fixture(second: &str, data: &[u8]) -> Package {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        zip.start_file(APP, options).unwrap();
        zip.write_all(&exe()).unwrap();
        zip.start_file(second, options).unwrap();
        zip.write_all(data).unwrap();
        package(zip.finish().unwrap().into_inner())
    }

    #[test]
    fn accepts_known_pair_and_requires_the_api_digest() {
        let mut pkg = fixture(CLI, &exe());
        let pair = verify(&pkg).unwrap();
        assert_eq!(pair.app, exe());
        assert_eq!(pair.cli, exe());
        pkg.digest = "0".repeat(64);
        assert!(verify(&pkg).is_err());
    }

    #[test]
    #[ignore = "run after scripts/package.ps1 to validate the release without executing it"]
    fn local_package() {
        use std::{fs, path::Path};

        let version: Version = env!("CARGO_PKG_VERSION").parse().unwrap();
        let name = format!("Windows-Island-v{version}-windows-x64.zip");
        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/dist");
        let manifest = fs::read_to_string(dist.join(format!("{name}.sha256"))).unwrap();
        let (digest, filename) = manifest
            .trim_end()
            .split_once("  ")
            .expect("SHA256 sidecar");
        assert_eq!(filename, name, "checksum must identify this exact archive");

        let zip = fs::File::open(dist.join(&name)).unwrap();
        let size = zip.metadata().unwrap().len();
        assert!(
            (1..=16 * 1024 * 1024).contains(&size),
            "release exceeds the 16 MiB download limit"
        );
        let mut bytes = Vec::new();
        zip.take(size + 1).read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len() as u64, size);

        // Use the updater's digest, layout, per-file limits and PE checks.
        // Staging inspects the launcher's version resource as data.
        let pkg = Package {
            version,
            bytes,
            digest: digest.to_owned(),
        };
        let pair = verify(&pkg).expect("updater must accept the packaged executables");
        let root = tempfile::tempdir().unwrap();
        let _staged = crate::update::install::stage(root.path(), pkg.version, &pair)
            .expect("packaged app version must match Cargo.toml");
        println!("Verified {name} and staged both executables");
    }

    #[test]
    fn rejects_unexpected_names_and_links() {
        for name in ["other.exe", "../island-dev.exe", "bin/island-dev.exe"] {
            assert!(verify(&fixture(name, &exe())).is_err());
        }
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        zip.start_file(APP, options).unwrap();
        zip.write_all(&exe()).unwrap();
        zip.add_symlink(CLI, APP, options).unwrap();
        assert!(verify(&package(zip.finish().unwrap().into_inner())).is_err());
    }

    #[test]
    fn rejects_invalid_archives_and_images_even_with_matching_digest() {
        let mut b = fixture(CLI, &exe()).bytes;
        b.pop();
        assert!(verify(&package(b)).is_err());
        assert!(verify(&package(vec![0; 120])).is_err());
        assert!(verify(&fixture(CLI, b"MZ")).is_err());
        let mut image = exe();
        image[68] = 0x4c;
        assert!(verify(&fixture(CLI, &image)).is_err());
    }
}
