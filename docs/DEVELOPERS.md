# Windows Island · Rust integration guide

Use one activity per piece of work you may want to return to. The overlay owns priority, animation, grouping and dismissal. Your tool publishes a complete snapshot whenever something meaningful changes.

## Try it in 17 seconds

Start **Windows Island.exe** and keep **Accept developer activities** enabled in its right-click menu. In PowerShell at the root of the checkout, run

```powershell
cargo run --locked -p island-sdk --example pipeline
```

Click the count to see a simulated checkout build, tests and preview release. Watch the test fail and recover. The demo removes its three rows when it finishes. If interrupted, run `cargo run --locked -p island-sdk --example pipeline -- --clear`. The source is in `crates/island-sdk/examples/pipeline.rs`.

## Publish from another Rust project

In your project's Cargo.toml, add these local dependencies. Use just `island-sdk` for custom publishers. `island-dev` adds the optional process and TCP adapters. The examples assume a sibling directory named `windows-island`. Adjust the relative paths to your checkout.

```toml
[dependencies]
island-sdk = { path = "../windows-island/crates/island-sdk" }
island-dev = { path = "../windows-island/crates/island-dev" }
```

Use this complete example as `src/main.rs`. Run it with `cargo run` while the island is open.

```rust
use island_sdk::{Activity, Kind, State};

fn main() -> Result<(), island_sdk::Error> {
    let job = Activity::new("shop.assets", "Storefront", Kind::Build);
    job.clone().detail("Bundling images").progress(72).publish()?;

    // Replace this pause with your build callback.
    std::thread::sleep(std::time::Duration::from_secs(3));

    job.state(State::Succeeded).detail("Assets ready").publish()
}
```

The same ID replaces the previous snapshot in place. For a failed callback send `job.state(State::Failed).detail("Image export failed").publish()?` instead of the success call. To withdraw an activity, call `island_sdk::remove("shop.assets")?`. Reuse the ID when retrying. Give parallel runs distinct IDs.

## Wrap your real tools

The next example runs Cargo tests in the current directory and watches an existing preview port after a successful exit. Press Ctrl+C to end the watcher. The server is independent.

```rust
use island_dev::{Job, Server};
use std::process::Command;

fn main() -> std::io::Result<()> {
    let result = Job::test("shop.tests", "Checkout tests")
        .run(Command::new("cargo").arg("test"))?;
    if result.success() {
        let mut preview = Server::new("shop.web", "Preview", 5173)?;
        preview.watch();
    }
    std::process::exit(result.code().unwrap_or(1));
}
```

- `Job::build` and `Job::test` inherit normal terminal I/O by default. Each returns the child's exit status, or an I/O error if it could not be started or waited on. Island delivery is best effort. Arguments, environment and logs stay out of activity snapshots.
- `Server::watch` checks the specified IPv4 loopback port roughly once per second. `poll()` checks once and returns whether a TCP connection succeeded. In a caller-owned loop, use `remove()` on shutdown. The checks send no application payload. Listening does not establish HTTP health.
- For tests with no desktop, use `run_with` or `poll_with` and a closure that collects snapshots. Both APIs report transitions and refresh active work every ten seconds.
- For a script, use `island-dev.exe --help` from the release folder (use `.\island-dev.exe --help` in PowerShell). Choose a short `--title` to avoid displaying the default working folder name. Build and test commands use process-specific IDs unless you pass `--id`. The CLI runs the executable following `--` and preserves its exit code.

## Choose an event

| Workflow | Kind | Typical transitions | What to show |
| --- | --- | --- | --- |
| Your AI tool | Ai | Running → Waiting → Running → Succeeded | A short phase like “Review needed”. Keep prompts and replies private. |
| Build | Build | Running → Succeeded or Failed | A stage and actual percentage if available |
| Tests | Test | Running → Failed → Running → Succeeded | Suite name, failed count or execution time |
| Local preview | Server | Waiting ↔ Ready → Removed | Explicit local port. The user can click Open for HTTP. |
| Any other job | Task | Running → Succeeded, Failed or Cancelled | The smallest useful status change |

ChatGPT on Windows uses a built-in watcher. It samples the English composer controls, so Finished means generation mode ended and may include cancellation. Publish callbacks directly if your own AI product can tell success and cancellation apart.

## Contract and limits

- Use 1–64 ASCII letters, digits, periods, hyphens or underscores for the ID. Tool IDs share one namespace. Prefix with your product and workspace. External IDs cannot replace the built-in ChatGPT, timer or media entries.
- Title is required, up to 96 characters. Detail is optional, up to 180 characters. Both are single-line. Progress is optional, from 0 to 100. A port is allowed only on Server, from 1 to 65535. Call `validate()` to catch invalid input before doing work.
- Running is the default. Publish the whole current snapshot, including any fields you want to retain. Periodically republish unchanged snapshots for long tasks. A server disappears after 35 seconds without an update. Other nonterminal tools expire after one hour. A dismissed waiting item can reappear on its next update.
- Fresh failures, waits, completions and ready states get up to eight seconds of prominence, then live work can take over. Progress and identical updates do not reset priority. **Clear done** removes successes and cancellations. Failures require individual dismissal. Results are held in memory, subject to replacement, explicit removal, the capacity limit, disabling developer activities or exiting.
- There are 32 external slots. At capacity, the host favors running, waiting and failed work over ready entries, then successes and cancellations. It drops a weaker new arrival or evicts the oldest member of the lowest eligible group. Existing IDs can always update or withdraw.
- The island SDK client sends a versioned packet using WM_COPYDATA on the same desktop. Publishing is synchronous, with a requested timeout of 500 ms. Publish from a worker for latency-sensitive apps. Success acknowledges queuing, without guaranteeing that a row stays visible. Handle `Error::NotRunning`, `Rejected` and `DeliveryFailed` without breaking unrelated work.
- Any local app able to send these messages may publish, replace or withdraw a tool ID. Treat activity text as untrusted and visible on screen. Keep secrets out of it. The host accepts no executable commands or arbitrary URLs. Only a deliberate click on a ready server opens `http://127.0.0.1:<port>/`. No network listener, background agent or cloud account is required by the island.

## Build a different island

| Reusable layer | What it owns |
| --- | --- |
| `crates/island-sdk` | Activity data, validation, versioned wire format and local publishing |
| `crates/island-core` | Platform-independent board, deterministic time, ordering, retention and expiration |
| `crates/island-dev` | Process and loopback adapters, library and CLI |
| `src/host.rs`, `src/hub.rs` | Windows messages, built-in providers and view selection |
| `src/board_ui.rs`, `src/ui.rs`, `src/model.rs` | Drawing, motion and hit regions |

For another integration, start with a producer in your own process. Map its callbacks to the existing states. Add a new kind only if the current model cannot express the needed behavior. For another presentation, reuse `island_core::Board` and feed `publish`, `expire`, `lead` and `ordered` a monotonic `Instant`. Keep the publisher independent of screen coordinates. The desktop host is single-instance.

### What to validate next

Our 80/20 hypothesis is that most interruptions involve checking whether work is still running, noticing when intervention is needed, or returning to a finished result. During a week of real work, note unnecessary app switches, missed completions, stale entries and misleading status changes. Prioritize the next adapter by how many of those interruptions it could prevent. There is no usage telemetry in this build.
