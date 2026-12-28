# Windows Island

A native Windows 11 overlay for AI replies, builds, tests and local servers. Check progress at the top of your screen while keyboard focus stays in your editor.

[Download for Windows x64](https://github.com/hasnainmumtaz/windows-island/releases/latest) · [Rust SDK](docs/DEVELOPERS.md) · [Build and release](CONTRIBUTING.md) · [Windows CI](https://github.com/hasnainmumtaz/windows-island/actions/workflows/windows.yml)

![A test failure in the compact island, four concurrent activities, ChatGPT generating and finished, and a focus timer](docs/images/overview.png)

*Screenshots from the native renderer using sample activities. The compact and expanded states are shown side by side.*

## Get started

1. Download the Windows x64 ZIP from [Releases](https://github.com/hasnainmumtaz/windows-island/releases/latest). Extract both files to a writable folder.
2. Run **Windows Island.exe**. Click the island or press **Ctrl+Alt+Space** to expand it. Right-click the island or the sunset icon in the notification area for settings and exit.
3. For a first test, start a focus timer or run one of the commands below. The Rust toolchain is only needed for building from source, the Cargo examples or your own Rust integration.

The portable app adds no startup entry or service. It saves display and tracking preferences to `island-settings.ini` alongside the executable. To update, exit from the tray and replace both executables in the same folder. The release ZIP leaves your settings alone. Binaries are unsigned.

## Track your work

| Activity | How to connect it | What you see |
| --- | --- | --- |
| ChatGPT | Use the Windows desktop app with **Track ChatGPT replies** enabled | Generating and Finished. Click the activity to return to ChatGPT. |
| Builds and tests | Wrap the command in `island-dev` or publish from Rust | Running, elapsed time and exit status. The SDK can also supply progress. |
| Local servers | Give `island-dev serve` one loopback port | Listening or Offline. Open a recognized HTTP preview from its detail view. |
| Focus and media | Open Focus or start playback in a compatible Windows player | A countdown, media controls and system volume |

Click the **+N** badge to see concurrent work. Failures and new results get up to eight seconds of prominence. Scroll the activity list to page through it. **Clear done** removes successes and cancellations. Dismiss failures individually. A new update to the same ID replaces that row. The board retains up to 32 external activities in memory.

![Build detail with a progress bar and server detail showing a localhost port and the Open action](docs/images/details.png)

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

- Pin the panel to keep it open. Press **Esc** to collapse it. The island hides over full-screen applications by default. Scroll over the compact island to adjust volume. The global shortcut is available if another app has not reserved it.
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
