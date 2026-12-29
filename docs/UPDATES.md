# Updates and recovery

Windows Island is portable. Both executables and `island-settings.ini` live in the folder you chose. Keep that folder writable and keep the filename **Windows Island.exe**. Development builds named `windows-island.exe` skip update checks.

**Upgrading from v0.7.0 or earlier?** Those versions expect a private repository. If you still have one after the switch to public access, [install v0.8.0 or later manually once](#install-a-release-manually). Keep `island-settings.ini` in place. If you already have v0.8.0 or later, you can keep using the built-in updater.

## Enable automatic updates

1. Right-click the island or its tray icon and enable **Update automatically**.
2. Choose **Check for updates** to check immediately. The same menu shows the installed version and update status.

With automatic updates enabled, the app checks shortly after launch and every 15 minutes while running. It uses the Windows system copy of `curl.exe` to contact GitHub anonymously. Public releases normally require no GitHub account or additional software.

If anonymous repository access fails, for example because of a rate limit or a private repository, the updater can use an existing [GitHub CLI](https://cli.github.com/) sign-in. To use this fallback, install GitHub CLI in its default Program Files location and check `gh auth status --hostname github.com`. If needed, run `gh auth login --hostname github.com` with an account that can read the repository. Windows Island does not store a GitHub token.

## How the app verifies updates

The updater checks the repository ID and name and accepts only a newer stable version. Before downloading the ZIP, it verifies the publisher’s signature over the versioned checksum using the public key embedded in the app. A missing or invalid signature stops the update. The updater compares the downloaded ZIP with the SHA-256 digest in GitHub’s release metadata, checks the two expected x64 executables and matches the app version to the release tag.

The detached signature covers the package. The individual executables have no Windows Authenticode signature. Versions through v0.6.1 rely on GitHub for their first upgrade. For that upgrade, independently confirm the ZIP digest with the maintainer.

## If settings cannot be saved

If settings cannot be read safely, the island disables ChatGPT tracking, Skydive docking, developer activities, secondary displays and automatic updates for the session. Check the tray for a warning. Close the app, resolve any file lock or encoding problem with `island-settings.ini`, then restart. A failed save leaves changes in memory only. Check your switches after restarting.

## When a restart is pending

Close the panel, minimize docked Skydive and leave full-screen mode. Allow active replies, builds and tests to finish. Finish or reset the focus timer. If the stopwatch is visible, note the elapsed time and select **Reset**. The updater waits even after **Stop** so a restart cannot erase the result while you still need it. Media and server watchers can continue.

After ten quiet seconds the updater rechecks the offer, verifies and stages the package, then confirms that GitHub still lists the same release before replacing both executables. New activity defers the restart. Saved preferences survive the restart. Activity history is held in memory and resets. If startup fails, the updater retries transient file locks and verifies both restored files before relaunching. A persistent lock leaves the backup available for manual recovery. On successful recovery, the restored app disables automatic updates. Check the tray for a warning if this preference could not be saved.

If a download fails, the current app keeps running. Check your connection and the installation folder’s write permissions. If GitHub has temporarily limited requests, try again later or use the [GitHub CLI fallback](#enable-automatic-updates). Turning off **Update automatically** cancels a pending automatic install. A manual check can still install an eligible release.

## Install a release manually

1. Download the Windows x64 ZIP and its matching `.sha256` file from the [latest release](https://github.com/hasnainmumtaz/windows-island/releases/latest). For a rollback, use the specific version in [Releases](https://github.com/hasnainmumtaz/windows-island/releases). From the download folder, run `Get-FileHash -Algorithm SHA256 -LiteralPath .\Windows-Island-v0.8.0-windows-x64.zip` in PowerShell, adjusting the filename for your version. Continue only if the hash matches the checksum file.
2. Exit Windows Island from its tray menu. Back up both current executables and `island-settings.ini` to a separate folder.
3. Extract **Windows Island.exe** and **island-dev.exe** into your existing installation folder. Replace only the two executables and leave `island-settings.ini` in place.
4. Launch **Windows Island.exe**. Confirm the version and your **Update automatically** preference in the tray menu.

## Roll back one installation

Disable **Update automatically** before quitting. If the app will not open, set `auto_update=false` at the top level of `island-settings.ini` before relaunching. If the file does not exist, create it with that line.

Use the [manual steps](#install-a-release-manually) with a known good version. To roll back from v0.8.0, use [v0.7.0](https://github.com/hasnainmumtaz/windows-island/releases/tag/v0.7.0). After the repository becomes public, returning from v0.7.0 to a newer version requires a manual upgrade. You can also copy both files from `.island-previous` after checking the file version. That folder holds the last automatic backup and can be older than the release you want.

Keep automatic updates off until the fix is published. Reverting a pull request does not change installed binaries. Maintainers can [ship a recovery release](../CONTRIBUTING.md#roll-back-a-release) with a higher version.
