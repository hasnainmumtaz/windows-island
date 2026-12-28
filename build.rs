use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=island.rc");
    println!("cargo:rerun-if-changed=island.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut compilers = Vec::from_iter(env::var_os("RC").map(PathBuf::from));
    compilers.push(PathBuf::from("rc.exe"));
    // Cargo may run outside a Visual Studio developer shell.
    if let Some(root) = env::var_os("ProgramFiles(x86)") {
        let kits = PathBuf::from(root).join(r"Windows Kits\10\bin");
        if let Ok(entries) = fs::read_dir(kits) {
            let mut paths: Vec<_> = entries
                .flatten()
                .map(|entry| entry.path().join(r"x64\rc.exe"))
                .filter(|path| path.is_file())
                .collect();
            paths.sort_unstable();
            compilers.extend(paths.into_iter().rev());
        }
    }

    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("island.res");
    for rc in compilers {
        if let Ok(status) = Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("island.rc")
            .status()
        {
            assert!(status.success(), "failed to compile island.rc");
            println!("cargo:rustc-link-arg-bins={}", res.display());
            return;
        }
    }
    println!("cargo:warning=rc.exe unavailable. Building without icon or version resources.");
}
