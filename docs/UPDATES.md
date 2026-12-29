# Updates and recovery

Windows Island is portable. Both executables and `island-settings.ini` live in the folder you chose. Keep that folder writable and keep the filename **Windows Island.exe**. Development builds named `windows-island.exe` skip update checks.

## Enable automatic updates

1. Install [GitHub CLI](https://cli.github.com/) in its default Program Files location. Run `gh auth status --hostname github.com` to check the current sign-in. If needed, run `gh auth login --hostname github.com` with an account that can read this private repository.
2. Right-click the island or its tray icon and enable **Update automatically**. Use **Check for updates** to check immediately.
3. Look for the installed version and status in the same menu. The app checks shortly after launch and every 15 minutes while running. Versions before v0.4.0 need a one-time [manual upgrade](#install-a-release-manually).

The app uses GitHub CLI authentication and does not store a GitHub token. It accepts only a higher stable version from the configured private repository. It compares the ZIP with the SHA-256 digest in GitHub's asset metadata, checks the two expected x64 executables and matches the application version to the release tag. Before downloading an update, the app verifies the versioned ZIP checksum against the embedded publisher key. Missing or invalid signatures stop the update. The detached signature covers the package. The individual executables have no Authenticode signature. Clients through v0.6.1 rely on GitHub for their first upgrade. For that upgrade, independently confirm the ZIP digest with the maintainer.

If settings cannot be read safely, the island disables ChatGPT tracking, Skydive docking, developer activities, secondary displays and automatic updates for the session. Check the tray for a warning. Close the app, resolve any file lock or encoding problem with `island-settings.ini`, then restart. A failed save leaves changes in memory only. Check your switches after restarting.

## When a restart is pending

Close the panel, minimize docked Skydive and leave full-screen mode. Allow active replies, builds and tests to finish. Finish or reset the focus timer. If the stopwatch is visible, note the elapsed time and select **Reset**. The updater waits even after **Stop** so a restart cannot erase the result while you still need it. Media and server watchers can continue.

After ten quiet seconds the updater rechecks the offer, verifies and stages the package, then confirms that GitHub still lists the same release before replacing both executables. New activity defers the restart. Saved preferences survive the restart. Activity history is held in memory and resets. If startup fails, the updater retries transient file locks and verifies both restored files before relaunching. A persistent lock leaves the backup available for manual recovery. On successful recovery, the restored app disables automatic updates. Check the tray for a warning if this preference could not be saved.

If a download fails, the current app keeps running. Check your GitHub access and write permissions. Turning off **Update automatically** cancels a pending automatic install. A manual check can still install an eligible release.

## Install a release manually

1. Choose a version in [Releases](https://github.com/hasnainmumtaz/windows-island/releases). Download the x64 ZIP and its matching `.sha256` file. Compare the checksum with `Get-FileHash -Algorithm SHA256 -LiteralPath .\Windows-Island-v0.7.0-windows-x64.zip`, adjusting the filename for your version.
2. Exit Windows Island from its tray menu. Keep a copy of both current executables and your preferences in a separate folder.
3. Extract **Windows Island.exe** and **island-dev.exe** together into the installation folder. Keep your `island-settings.ini`.
4. Launch **Windows Island.exe** and confirm the version from the tray menu.

## Roll back one installation

Disable **Update automatically** before quitting. If the app will not open, set `auto_update=false` at the top level of `island-settings.ini` before relaunching. If the file does not exist, create it with that line.

Use the [manual steps](#install-a-release-manually) with a known good version. To roll back from v0.7.0, use [v0.6.1](https://github.com/hasnainmumtaz/windows-island/releases/tag/v0.6.1). You can also copy both files from `.island-previous` after checking the file version. That folder holds the last automatic backup and can be older than the release you want.

Keep automatic updates off until the fix is published. Reverting a pull request does not change installed binaries. Maintainers can [ship a recovery release](../CONTRIBUTING.md#roll-back-a-release) with a higher version.
