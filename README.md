<p align="center">
  <img src="docs/images/island.png" width="76" height="76" alt="">
</p>

<h1 align="center">Windows Island</h1>

<p align="center">
  Follow AI replies, builds, tests and local servers without leaving your editor.<br>
  A portable desktop overlay for Windows 11, built in Rust.
</p>

<p align="center">
  <strong><a href="https://github.com/hasnainmumtaz/windows-island/releases/latest">Download for Windows x64</a></strong>
  &nbsp; · &nbsp; <a href="https://windowsisland.vercel.app">Website</a>
  &nbsp; · &nbsp; <a href="#quick-start">Quick start</a>
  &nbsp; · &nbsp; <a href="docs/DEVELOPERS.md">Rust SDK</a>
  &nbsp; · &nbsp; <a href="https://github.com/hasnainmumtaz/windows-island/releases">Release notes</a>
</p>

![Expanded activity list alongside compact views of a failed test, a ChatGPT reply, a build at 72% and a listening server](docs/images/overview.png)

## Quick start

1. Download the **Windows x64 ZIP** from the [latest release](https://github.com/hasnainmumtaz/windows-island/releases/latest). Choose the file ending in `-windows-x64.zip`. The source archives require a local build.
2. Extract both executables into a writable folder and run **Windows Island.exe**. Keep **island-dev.exe** beside it for terminal integrations.
3. Click the island or press <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd>. Start a focus timer to try it, or open **Activities** to see running work.

**Already using v0.7.0 or earlier?** After the repository becomes public, [upgrade manually once](docs/UPDATES.md#install-a-release-manually). Replace both executables in your existing folder and keep `island-settings.ini`.

The app runs without an installer or background service. It saves preferences alongside the executables. New update packages require a publisher signature. The executables have no Windows Authenticode signature. See [updates and recovery](docs/UPDATES.md).

### Start with Windows

Right-click the island or its tray icon and select **Start with Windows** to open it automatically when you sign in. Clear the same option to remove the entry. This applies only to your Windows account. New installations leave it off until you opt in.

The checkmark reflects the registered launcher. Windows can also disable startup apps in **Settings → Apps → Startup**. In-place updates keep the same launcher path. Before moving or deleting the portable folder, clear the option in the old copy. You can turn it on again from the new location.

## Arrange your displays

Drag the compact island to move it. Each screen remembers its own position. Open the panel on one monitor and the others keep showing the same activity in compact form.

![Two displays with a shared focus timer at 22 minutes and 27 seconds. The panel is open on the left and the compact timer is near the right edge.](docs/images/displays.png)

| Action | Control |
| --- | --- |
| Open the panel on the display under the pointer | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> |
| Keep the panel open or collapse it | Click the pin or press <kbd>Esc</kbd> to collapse |
| Adjust the system volume | Scroll over the compact island |
| Return islands to the top center | Right-click → **Reset island positions** |
| Use only the primary display | Right-click → clear **Show on all displays** |

Right-click the island or the sunset icon in the system tray for settings. By default, a full-screen app hides only the island on that display.

### Focus timer and stopwatch

Open **Time** to see **Focus** and **Stopwatch** together. Click the countdown to edit minutes and seconds. Type a duration such as `18:30`, use Tab to move between fields, or click the arrows. Press Enter or select the checkmark to save. Esc cancels an edit.

![The Time panel and compact island showing a countdown, stopwatch, build progress, muted microphone and 75% brightness](docs/images/timers.png)

The countdown accepts one second through two hours. Pause it to edit the time remaining. Reset returns to the last duration you set. At zero, the island plays your Windows reminder sound once. To keep the visual alert silent, right-click the island and clear **Ring when focus ends**.

Press play beside **Stopwatch** to start. Both clocks can run together and stay on the compact island above your current activity. Use the play or pause button beside the elapsed time to resume or pause. The square stops the stopwatch and leaves the final time on the island. Press play to continue from that time or the circular arrow to reset and remove it. Click either clock to open **Time**, or the activity below to see **Activities**.

### Microphone and brightness

Mute or unmute the default Windows microphone to see **Mic muted** or **Mic unmuted**. Adjust brightness with your keyboard or the Windows slider to see the new percentage. Changes that overlap appear together. Look below any active clocks on the compact island or in the header of the open panel.

![Compact island showing a muted microphone, an unmuted microphone and screen brightness at 75%](docs/images/feedback.png)

Both indicators are on by default. Right-click the island to turn off **Show microphone mute changes** or **Show brightness changes** independently. The island reads the system mute flag without recording audio. App-only mute buttons and monitor controls that don't tell Windows about a change won't trigger an indicator.

### Winter scene

<img src="docs/images/winter-full.png" width="344" alt="Winter clock with the snowman and a green charging battery">

From December through February, a snowman replaces the sun on the idle clock. Hover over the clock for a wave. Over 45 seconds, small patches of snow join into a ridge along the top of each island. The snow follows the island when you drag it or switch activities. It pauses while the island is hidden or attached to Skydive.

![Snow building up on the clock after 0, 5, 20 and 45 seconds, from left to right.](docs/images/snow-drift.png)

Right-click the island or its tray icon and choose **Winter scene** to switch between **Automatic**, **Always on** and **Off**. Turning the scene off clears the snow. With **Animation effects** off in Windows, the snow is already settled and the scene stays still.

### Skydive

Open Skydive to dock its native controls inside the island. Drag the Skydive bar to move them together. Near an edge, the clock and activity indicator move to the side with room. Click either to open the panel below the controls.

![Two Windows captures of the Skydive text field. The clock and activity indicator flank the centered field and move to its right at the left edge.](docs/images/skydive.png)

The island follows the voice controls between displays, too. Minimize Skydive to restore your saved position, or clear **Dock Skydive** to keep the overlays separate. Use Skydive itself to mute the microphone or stop a task.

### ChatGPT replies

Keep each conversation in a separate ChatGPT desktop window. The island counts replies in progress and marks finished ones with a check. Select a chat in **Activities** to return to its window. The **+N** badge opens the list of other activities.

<details>
<summary>View simultaneous replies and detection limits</summary>

![Three ChatGPT windows with two replies generating and one finished](docs/images/chats.png)

**Track ChatGPT replies** uses English composer buttons exposed through Windows UI Automation. The numbers identify windows for the current session. Hidden conversations sharing a composer and browser tabs cannot be counted independently. **Finished** means generation stopped, including after a cancellation or error.

</details>

## Connect your tools

Run commands from your project directory in PowerShell. Adjust the path to your installation.

```powershell
$dev = 'D:\WindowsIsland\island-dev.exe'
& $dev build --id shop.build --title "Storefront" -- cargo build
& $dev test --id shop.tests --title "Checkout tests" -- cargo test
& $dev serve 5173 --title "Storefront preview"
```

Builds and tests keep their terminal output and exit codes. The last command watches an existing local TCP port until <kbd>Ctrl</kbd> + <kbd>C</kbd>. A listening port indicates that connections are accepted. It does not establish application health.

<details>
<summary>View a build and a local preview</summary>

![Build progress supplied by the SDK and a local server with an Open action for port 5173](docs/images/details.png)

The [Rust SDK](docs/DEVELOPERS.md#publish-from-another-rust-project) lets your tool publish a percentage, a description and a final result under one activity ID. Try the [sample pipeline](docs/DEVELOPERS.md#try-it-in-17-seconds) or [build a different island](docs/DEVELOPERS.md#build-a-different-island) on the same core.

</details>

## Updates and privacy

- **Updates** on v0.8.0 and later check public releases without a GitHub sign-in. The updater can use an existing GitHub CLI sign-in if anonymous access fails. Check your version in the tray menu. See [updates and recovery](docs/UPDATES.md) for verification and rollback.
- **ChatGPT and Skydive** provide window or control metadata. Windows Island does not read your messages, capture the screen or start the microphone. [Skydive's own permissions](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows) still apply.
- **Developer activity** travels through local Windows messages. Keep sensitive data out of activity labels. Turn off **Accept developer activities** to stop receiving them.

## Get involved

Building an integration? Start with the [developer guide](https://windowsisland.vercel.app/developers). For changes to the app, [build it on Windows](CONTRIBUTING.md#build-on-windows) and [open a pull request](CONTRIBUTING.md#make-an-update). Bug reports, test cases and documentation fixes are welcome.

[Get support](SUPPORT.md) · [Contributing](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Report a security issue](SECURITY.md) · [Windows CI](https://github.com/hasnainmumtaz/windows-island/actions/workflows/windows.yml)

Windows Island is licensed under the [MIT License](LICENSE).

Windows Island is independent of OpenAI. ChatGPT, Skydive and their marks belong to OpenAI. The activity and display examples use sample data rendered by the Windows app. The Skydive examples use captured Windows controls.
