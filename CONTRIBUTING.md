# Working on Windows Island

## Build on Windows

Install the stable x64 MSVC toolchain from [rustup](https://rustup.rs/) and Visual Studio Build Tools with Desktop development with C++ and the Windows SDK. Run in PowerShell with GitHub access to this private repository.

```powershell
git clone https://github.com/hasnainmumtaz/windows-island.git
Set-Location windows-island
rustup component add rustfmt
cargo fmt --all --check
cargo test --workspace --locked
cargo build --workspace --release --locked
.\target\release\windows-island.exe
```

The second binary is `target\release\island-dev.exe`. Running a second overlay expands the existing instance. Exit your old instance from its tray menu before trying a new binary. Keep local settings, generated binaries and credentials out of Git.

## Make an update

1. Pull the latest main branch with `git switch main` and `git pull --ff-only`. Create a short branch with `git switch -c feature/my-change`.
2. Add behavior tests in the relevant crate. Keep integrations independent of rendering. Update [the SDK guide](docs/DEVELOPERS.md) if the contract changes.
3. Run the checks above. Regenerate the screenshots when the appearance changes. Stage only the intended files and review `git diff --cached`.
4. Commit, push the branch with `git push -u origin HEAD`, then open a pull request. Check the Windows build before merging.

### Optional desktop checks

Close the island and use an unlocked Windows desktop without a full-screen app for the overlay test. The extra CLI check opens a temporary loopback listener and runs a child process with a known failure code.

```powershell
$env:ISLAND_TEST_EXE = (Resolve-Path .\target\release\windows-island.exe).Path
$env:ISLAND_TEST_DEV = (Resolve-Path .\target\release\island-dev.exe).Path
cargo test --locked --test overlay -- --ignored --nocapture
```

Run the following while the ChatGPT desktop app is generating a response. It checks live button detection and an isolated Stop-to-Send transition.

```powershell
cargo test --locked --bin windows-island chat:: -- --ignored --test-threads=1
```

### Update the screenshots

The [screenshot test](src/screenshots.rs) uses fixed sample data and the same Rust painting functions as the real window. It writes PNGs to `target/screenshots`. Keep the ChatGPT Windows app open to include its installed icon. The test does not capture the desktop. Inspect both images before copying.

```powershell
cargo test --locked --bin windows-island screenshots::render_docs -- --ignored --exact
Copy-Item -LiteralPath .\target\screenshots\overview.png, .\target\screenshots\details.png -Destination .\docs\images -Force
```

## Package and release

The [Windows workflow](.github/workflows/windows.yml) checks formatting, runs automated tests, compiles the release workspace and uploads a **windows-x64** artifact on pushes, pull requests and manual runs. Desktop tests stay local. A pushed version tag also creates a GitHub Release in this private repository. Builds do not modify a running installation.

After a release build, create a portable ZIP and checksum locally with PowerShell 7.

```powershell
pwsh -File .\scripts\package.ps1
Get-ChildItem .\target\dist -File
```

To ship a new version, update the root version in `Cargo.toml` and all version resources in `island.rc`. Refresh and review `Cargo.lock` with `cargo check --workspace`. Run the tests, build and package again. Merge the changes and wait for a passing Windows workflow on main. Tag the verified commit using its version.

```powershell
git switch main
git pull --ff-only
$version = (Get-Content -Raw .\Cargo.toml | Select-String '(?m)^version = "([0-9]+\.[0-9]+\.[0-9]+)"').Matches[0].Groups[1].Value
git tag -a "v$version" -m "Windows Island $version"
git push origin "v$version"
```

Check the release ZIP and its SHA256 file in [Releases](https://github.com/hasnainmumtaz/windows-island/releases). The ZIP contains only **Windows Island.exe** and **island-dev.exe**. A checksum detects a corrupted download. These executables are unsigned.
