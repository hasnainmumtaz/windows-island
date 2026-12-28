# Windows Island

A native Windows 11 overlay for AI replies, builds, tests and local servers. Check progress at the top of each screen while keyboard focus stays in your editor.

[Download for Windows x64](https://github.com/hasnainmumtaz/windows-island/releases/latest) · [Rust SDK](docs/DEVELOPERS.md) · [Build and release](CONTRIBUTING.md) · [Windows CI](https://github.com/hasnainmumtaz/windows-island/actions/workflows/windows.yml)

![A test failure in the compact island, four concurrent activities, ChatGPT generating and finished, and a focus timer](docs/images/overview.png)

*Screenshots from the native renderer using sample activities. The compact and expanded states are shown side by side.*

## Get started

1. Download the Windows x64 ZIP from [Releases](https://github.com/hasnainmumtaz/windows-island/releases/latest). Extract both files to a writable folder.
2. Run **Windows Island.exe**. Click the island or press **Ctrl+Alt+Space** to expand it. Right-click the island or the sunset icon in the notification area for settings and exit.
3. For a first test, start a focus timer or run one of the commands below. The Rust toolchain is only needed for building from source, the Cargo examples or your own Rust integration.

The portable app adds no startup entry or service. It saves display and tracking preferences to `island-settings.ini` alongside the executable. Settings survive updates. The binaries are unsigned.

## Using multiple displays

Windows Island starts at the top center of each connected display. Drag a compact island to move it within its screen. Each display remembers its own position after a restart. Right-click and choose **Reset island positions** to restore the defaults. Both screens show the same live activities, focus timer and media session, with a single tray icon. Each island uses its own display's scaling and work area.

- Click an island to open the panel there. The other screens keep their compact views. Click another island to move the controls.
- **Ctrl+Alt+Space** opens the panel on the display under your pointer. Use it again to collapse the panel.
- Right-click and clear **Show on all displays** for primary-only mode. This setting is saved with the other tray preferences.
- By default a foreground full-screen window hides the island only on the screen it covers. Connecting or disconnecting a monitor updates the layout automatically.

## Skydive

Open Skydive as usual. With **Dock Skydive** enabled, Windows Island wraps around the native text field or the moving voice logo, label and action buttons. Drag the Skydive bar to move the combined island. The clock and activity indicator switch sides near the screen edges. The dock follows Skydive between monitors while keeping your standalone positions saved. The other monitor keeps its normal compact view. Click the clock or the activity icon to expand the panel below the controls.

- To use the separate overlays again, right-click the island or its tray icon and clear **Dock Skydive**. The setting is saved as `dock_skydive`.
- Hiding or quitting Windows Island leaves Skydive running independently. Minimize Skydive to restore your saved island position. Use Skydive's own controls to mute it or stop a task.
- This is visual docking. Windows Island checks window identities, visibility and region bounds. It does not read the text field, capture the screen, start the microphone, or send input to Skydive. [Skydive's screen and microphone behavior](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows) still applies.
- Docking relies on the current Windows layout. If a future version changes the window identities or stops exposing its control regions, the island may stay separate.

## Automatic updates

**From v0.4.0**, the portable app checks this private repository shortly after launch and every 15 minutes while running. Older installations need a one-time manual upgrade. Exit the island from the tray and replace both executables with those from the latest ZIP.

1. Install [GitHub CLI](https://cli.github.com/) in its default Program Files location. Sign in once using `gh auth login --hostname github.com` with an account that can read this private repository. If you already have access, keep your existing sign-in.
2. Keep the filename **Windows Island.exe** and run it from a writable folder. The updater uses the CLI's existing authentication. Windows Island does not save a GitHub token.
3. Right-click the island or tray icon to see the installed version and check status. **Check for updates** looks now and applies any eligible update. **Update automatically** controls scheduled checks. Turning it off cancels any pending automatic install. Manual checks still work.

The app installs only a higher stable `vX.Y.Z` from the configured private repository. It compares the ZIP with the SHA-256 digest from GitHub's asset metadata, checks the exact pair of x64 executables and matches the app's Windows version to the tag. This trusts whoever can publish releases to this repository. The checksum is not a publisher signature.

The restart waits for the panel to close, Skydive to undock, full-screen suppression to end and active replies, timers and jobs to settle. Server watchers and media can continue. After ten quiet seconds it replaces both executables and restarts. Current settings stay in place. Activity history is in memory and resets on restart. The previous pair stays in `.island-previous`. A failed startup triggers rollback and turns automatic updates off.

If a check fails, the current app keeps running. Check `gh auth status`, access to the private repository and write permissions in the install folder. Development binaries under `target` use the name `windows-island.exe` and skip updates.

## Track your work

| Activity | How to connect it | What you see |
| --- | --- | --- |
| ChatGPT | Use the Windows desktop app with **Track ChatGPT replies** enabled | See how many replies are generating or finished. Select a chat row to return to its window. |
| Builds and tests | Wrap the command in `island-dev` or publish from Rust | Running, elapsed time and exit status. The SDK can also supply progress. |
| Local servers | Give `island-dev serve` one loopback port | Listening or Offline. Open a recognized HTTP preview from its detail view. |
| Focus and media | Open Focus or start playback in a compatible Windows player | A countdown, media controls and system volume |

Click the **+N** badge to see concurrent work. Failures and new results get up to eight seconds of prominence. Scroll the activity list to page through it. **Clear done** removes successes and cancellations. Dismiss failures individually. A new update to the same ID replaces that row. The board retains up to 32 external activities in memory.

![Build detail with a progress bar and server detail showing a localhost port and the Open action](docs/images/details.png)

## Parallel ChatGPT replies

The compact island uses the ChatGPT icon when available. With several ChatGPT windows, the first count shows replies still generating. A checkmark counts completed replies. A separate **+N** counts other activities when the ChatGPT summary leads.

![A single reply, three replies, a mixed state with two generating and one finished, and three completed replies beside the per-window activity list](docs/images/chats.png)

Click the pill to expand **Activities**. Each monitored window gets a number when it first starts generating. The number stays with that window for this session. Click a row to focus its window, or use **×** to dismiss one completed reply. Closing a window removes its row. A new reply in the same window reuses its number.

For independent tracking, keep each conversation in a separate ChatGPT desktop window with its composer accessible. The island cannot count hidden conversations sharing the same composer. Switching threads in a window can interrupt detection. Numbers identify windows, and do not reveal conversation titles.

## From your terminal

Set the CLI path to your extracted folder. Run these examples from a Rust project in PowerShell. The server command watches an existing TCP listener until Ctrl+C.

```powershell
$dev = 'D:\WindowsIsland\island-dev.exe'
& $dev build --id shop.build --title "Storefront" -- cargo build
& $dev test --id shop.tests --title "Checkout tests" -- cargo test
& $dev serve 5173 --title "Storefront preview"
```

Use separate terminals for parallel work. Build and test commands keep their terminal output and exit codes even when the overlay is closed. The island only tracks the commands and ports you specify. A listening TCP socket does not guarantee a healthy web application.

## From Rust

Add the [SDK](crates/island-sdk) to your project. From a sibling checkout, run `cargo add island-sdk --path ../windows-island/crates/island-sdk`. With the desktop app running, publish complete snapshots under a stable ID.

```rust
use island_sdk::{Activity, Kind, State};

fn main() -> Result<(), island_sdk::Error> {
    let build = Activity::new("shop.assets", "Storefront", Kind::Build);
    build.clone().detail("Bundling images").progress(72).publish()?;
    // Send the next update from your build completion callback.
    build.state(State::Succeeded).detail("Assets ready").publish()
}
```

For a 17-second demonstration with a failed test and a successful retry, run `cargo run --locked -p island-sdk --example pipeline` in this checkout. The demo clears its rows on completion. See the [integration guide](docs/DEVELOPERS.md) for examples and the [workspace map](docs/DEVELOPERS.md#build-a-different-island) for building another interface on the same Rust core.

## Controls and privacy

- Pin the panel to keep it open. Press **Esc** to collapse it. Scroll over the compact island to adjust volume. The global shortcut is available if another app has not reserved it.
- ChatGPT status comes from English composer buttons exposed through Windows UI Automation. The watcher does not read message text or window titles. **Finished** means generation mode ended. Cancellation, errors or switching conversations may look the same. Very brief replies, browser tabs and windows without accessible controls can be missed.
- Tool updates travel through local Windows messages. Apps on the same desktop that can send these messages may replace a tool ID. Use non-sensitive labels. The receiver accepts a numeric loopback port for the Open action. It does not run publisher commands. Disable **Accept developer activities** to clear and stop receiving tool updates.
- Windows Island is independent of OpenAI. ChatGPT and the Blossom logo belong to OpenAI. The overlay loads the icon locally from the installed desktop app when available.

## Build locally

Use Windows x64, stable Rust MSVC, the Visual Studio C++ Build Tools and the Windows SDK.

```powershell
cargo test --workspace --locked
cargo build --workspace --locked --release
.\target\release\windows-island.exe
```

[Development and release instructions](CONTRIBUTING.md) cover testing, screenshots, packaging and version tags.
