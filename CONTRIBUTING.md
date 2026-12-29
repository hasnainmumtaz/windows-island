# Working on Windows Island

Thanks for helping improve Windows Island. A small fix to the docs, a reproducible bug or a test for a display setup we missed can all help.

- [Get help or suggest a feature](SUPPORT.md). For a larger change, discuss the workflow with the maintainer before writing code.
- [Explore the app](https://windowsisland.vercel.app) or [start a developer integration](https://windowsisland.vercel.app/developers).
- [Build locally](#build-on-windows), [make an update](#make-an-update) and [check your changes](#required-checks).

Please follow the [code of conduct](CODE_OF_CONDUCT.md) and [report security concerns privately](SECURITY.md). Windows Island uses the [MIT License](LICENSE).

## Build on Windows

Install the stable x64 MSVC toolchain from [rustup](https://rustup.rs/) and Visual Studio Build Tools with Desktop development with C++ and the Windows SDK. Run the following commands in PowerShell.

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

If you cannot push to the project repository, [fork it](https://github.com/hasnainmumtaz/windows-island/fork), clone your fork and sync it with the project before making changes. Push your branch to your fork and target `hasnainmumtaz/windows-island` in the pull request.

1. Pull the latest main branch with `git switch main` and `git pull --ff-only`. Create a short branch with `git switch -c feature/my-change`.
2. Add behavior tests in the relevant crate. Keep integrations independent of rendering. Update [the SDK guide](docs/DEVELOPERS.md) if the contract changes.
3. Run the checks above. Regenerate the screenshots when the appearance changes. Stage only the intended files and review `git diff --cached`.
4. Commit, push the branch with `git push -u origin HEAD`, then open a pull request into `main`. Include the user-visible change, test evidence and rollback steps. Wait for the Windows checks on the latest head. Use a merge commit or squash for a clear revert point. Keep direct changes off `main` and `stable`.

### Optional desktop checks

Close the island and use an unlocked Windows desktop without a full-screen app for the overlay test. The test runs a disposable copy with isolated settings. It checks one island per screen, independent panel expansion, shared SDK results and position persistence after dragging and restarting. The extra CLI check opens a temporary loopback listener and runs a child process with a known failure code.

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

The [screenshot test](src/screenshots.rs) uses fixed sample data and the same Rust painting functions as the real window. It writes PNGs to `target/screenshots`. Keep the ChatGPT Windows app open to include its installed icon. The test does not capture the desktop. Inspect the images before copying.

```powershell
cargo test --locked --bin windows-island screenshots::render_docs -- --ignored --exact
cargo test --locked --bin windows-island screenshots::render_timers -- --ignored --exact
cargo test --locked --bin windows-island screenshots::render_winter -- --ignored --exact
Copy-Item -LiteralPath .\target\screenshots\overview.png, .\target\screenshots\details.png, .\target\screenshots\chats.png, .\target\screenshots\displays.png, .\target\screenshots\feedback.png, .\target\screenshots\timers.png, .\target\screenshots\winter-full.png -Destination .\docs\images -Force
```

For the Skydive gallery, capture only the combined bar with an empty composer at the center and edge. Use the same display scale for both. Inspect the crops for private content before staging them locally as `target/screenshots/input-center.png` and `target/screenshots/input-edge.png`. Run `cargo test --locked --bin windows-island screenshots::skydive_gallery -- --ignored --exact`, inspect `target/screenshots/skydive.png` and copy only the finished gallery into `docs/images`. The README mark is the 256-pixel PNG from `island.ico`.

## Package and release

The [Windows workflow](.github/workflows/windows.yml) checks formatting, runs automated tests, compiles the release workspace and uploads a **windows-x64** artifact on pushes, pull requests and manual runs. CI uses synthetic ChatGPT windows and an isolated desktop for overlay tests. A version tag starts the draft release workflow. Only publishing a stable release makes it available to installed clients. Review the exact tagged commit and verify that both files are ready to ship.

After a release build, create a portable ZIP and checksum locally with PowerShell 7.

```powershell
pwsh -File .\scripts\package.ps1
Get-ChildItem .\target\dist -File
```

To ship a new version, update the root version in `Cargo.toml` and all version resources in `island.rc`. Refresh and review `Cargo.lock` with `cargo check --workspace`. Run the tests, build and package again. Use a release pull request into `stable` from the tested candidate. Keep `stable` at the previous published source until the candidate passes Windows CI. Link the full comparison with the previous tag, record the tests and merge with a **merge commit**. Its first parent is the rollback point. Keep the branch for future releases.

Bring the reviewed release into `main` by pull request. Confirm the resulting tree matches the release tree, wait for a passing Windows workflow on the exact commit and tag that commit. If the trees differ, resolve the difference through a PR before tagging. Never move a published tag.

```powershell
git switch main
git pull --ff-only
git fetch origin stable
git diff --exit-code origin/stable HEAD
if ($LASTEXITCODE) { throw 'Release and main differ' }
$version = (Get-Content -Raw .\Cargo.toml | Select-String '(?m)^version = "([0-9]+\.[0-9]+\.[0-9]+)"').Matches[0].Groups[1].Value
git tag -a "v$version" -m "Windows Island $version"
git push origin "v$version"
```

Tags create a **draft** only. The workflow requires a merged PR on each branch, identical main and stable source trees, the exact main commit and a passing main push build. The same checks run on the signing machine. Verify the root version, the trusted signing scripts and the publisher key against your reviewed checkout before continuing.

### Sign and publish

Use PowerShell 7.3 or later on the signing machine. Its Windows profile holds the non-exportable P-256 key `WindowsIsland.Release.P256.v1`. The repository and Actions runners receive only the public key. Preserve the profile. Before changing machines, ship a reviewed transition release signed by the current key containing the new public key. If the key is lost, distribute a verified manual upgrade through a separately trusted channel.

Download the tag run’s **windows-x64** artifact into a clean folder. Verify the final ZIP using the previous updater and the current package checks. Compute the ZIP’s SHA-256 locally. Supply that value from the reviewed artifact, independently of the draft. From a clean checkout of the tag, run the following commands with the artifact path and release tag set for this build.

```powershell
./scripts/publish-release.ps1 -SelfTest
$expected = (Get-FileHash -Algorithm SHA256 -LiteralPath $artifactZip).Hash
./scripts/publish-release.ps1 -Tag $tag -ExpectedSha256 $expected
```

The script checks both branches, the tag, CI and the draft. It signs the exact ASCII checksum line (lowercase digest, two spaces, versioned ZIP filename, LF) with ECDSA P-256 and SHA-256. The signature is a 64-byte IEEE P1363 file named after the ZIP with a `.sig` suffix. It uploads the signature and checks all three asset digests before publishing. If interrupted, inspect the draft and its assets before starting over. Never publish a draft manually without verifying its signature.

Immutable releases lock published assets. Correct a mistake with a higher version. No automatic update client through v0.6.1 can enforce this new key on its first upgrade. For that transition verify the artifact independently.

## Required checks

The Windows workflow runs on pull requests, both release branches (`main` and `stable`), version tags and manual dispatch. A weekly RustSec check also runs on the default branch. The tag job can only draft a release after the dependency audit and Windows build pass.

The Windows runner checks formatting, workspace tests, the release policy, synthetic ChatGPT windows, release packaging and an isolated overlay lifecycle. It stages the ZIP through the same archive reader and version checks as the installed updater. The overlay test needs a desktop without another running island. Leave that test to an isolated runner if you use the island on your development machine.

Run these additional checks locally after packaging, from the repository root.

```powershell
cargo audit
./tests/release-gate.ps1
cargo test --locked --bin windows-island chat::native_test:: -- --ignored --test-threads=1
cargo test --locked --offline --bin windows-island update::archive::tests::local_package -- --ignored --exact --nocapture
```

For release acceptance, check two physical monitors with different scale factors, change the primary display, reconnect a monitor and verify remembered positions. Check a muted Skydive dock through a drag and release. Use live voice or ChatGPT only with the operator’s consent. Screenshot generators are maintenance tools and require their own reviewed inputs.

## Test the updater

The normal workspace tests cover version ordering, repository selection, bad ZIPs, checksums, idle detection and file restoration. Run the following optional checks against the latest signed stable release. The first verifies the download and the second validates both executables and stages them in a temporary directory. Neither runs or installs the downloaded files. The updater starts with anonymous access through Windows `curl.exe` and can use a signed-in GitHub CLI if the repository is private or GitHub limits anonymous requests.

```powershell
cargo test --locked --bin windows-island update::github::tests::public_or_private_download -- --ignored --exact --nocapture
cargo test --locked --bin windows-island update::install::tests::published_package -- --ignored --exact --nocapture
```

Keep the release contract compatible with existing clients. Upload exactly one `Windows-Island-vX.Y.Z-windows-x64.zip` under 16 MiB. It must contain only `Windows Island.exe` and `island-dev.exe` at the root. Preserve the `--after-update` readiness signal, the CLI filename and the per-user installation location. The updater verifies the publisher signature over the versioned checksum and compares the downloaded ZIP with the [GitHub release asset digest](https://docs.github.com/en/rest/releases/assets#get-a-release-asset). It rejects missing digests and ignores draft, prerelease, duplicate-version and downgrade offers. The separate SHA256 file remains useful for manual downloads.

## Roll back a release

For one machine, see [manual recovery](docs/UPDATES.md#roll-back-one-installation). The updater rejects downgrades, so a Git revert alone cannot repair installations.

1. Identify the release PR merged into `stable` and its first parent. Check the comparison against the previous stable tag. The later synchronization PR into `main` may contain only documentation.
2. Create a clean recovery branch from the affected release. For a release merge commit, use `git revert --no-commit -m 1 <release-merge-sha>`. Review the resulting diff against the previous tag. Preserve any newer unrelated work. Use a targeted fix instead if reverting the entire release would discard needed changes.
3. Set a **higher** unused version in `Cargo.toml` and `island.rc`, refresh `Cargo.lock`, test and package. For example, a recovery after v0.8.0 could ship as v0.8.1 if that version is available.
4. Run the same release PR, synchronization and verification steps. Publish the new tag only after checks pass. Verify the ZIP with `published_package` and confirm a client on the affected version can see the higher release. Clients on v0.7.0 or earlier need [one manual upgrade](docs/UPDATES.md#install-a-release-manually) once the repository is public.
